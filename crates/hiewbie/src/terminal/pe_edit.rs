//! The PE summary F2 and F3 functions, the ObjTbl editor and the DOS header
//! list of OldHdr F3, as in HIEW 8.63.
//!
//! The header lists and the section table change working copies only. Update
//! plans the changed bytes as a reviewed change and stages it as one
//! undoable overwrite, so F9 in the view saves it and Escape there discards it.

use hiewbie_core::formats::pe_edit::{
    self as core_edit, Choice, FieldValues, PeField, PeFieldKind, PeReview, SectionTable,
};
use hiewbie_core::formats::{BinaryFormat, Executable, HeaderFieldValue, HeaderFieldView};
use hiewbie_core::{ByteSource, Error, codepage, file_text};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::super::field::Field;
use super::super::modal_keys::{self, Binding};
use super::super::pe_header::{MACHINES, SUBSYSTEMS, section_name};
use super::super::render::{
    ACTIVE_SEARCH_FIELD, FOCUSED_ROW, HEADER, PANEL, dimmed_dialog_at, dimmed_dialog_layout, popup,
    render_compact_alert, render_dimmed_question,
};
use super::super::{
    AnalysisPreparation, Command, EntryColumn, FileAccess, FileOffset, Help, HelpTopic, KeyCode,
    KeyEvent, KeyModifiers, Ui, ViewMode, escaped_text, is_control_char,
};
use super::{AnalysisAction, AnalysisDialog, AnalysisPage, pe_directories};
use crate::settings::cursor::CaretMode;

/// The header list on magenta, as HIEW 8.63 draws its HeaderEdit panel.
const LIST: Style = Style::new().fg(Color::Black).bg(Color::Magenta);
const LIST_ROW: Style = Style::new().fg(Color::White).bg(Color::Magenta);
const LIST_CHANGED: Style = Style::new().fg(Color::LightYellow).bg(Color::Magenta);
const FOCUSED_CHANGED: Style = Style::new().fg(Color::LightYellow).bg(Color::Black);
const BITS_CHANGED: Style = Style::new().fg(Color::White).bg(Color::Gray);

const LIST_WIDTH: u16 = 76;
const EDITOR_HEIGHT: u16 = 5;
const BITS_WIDTH: u16 = 54;
const SHIFT_WIDTH: u16 = 23;
const SHIFT_LIMIT: usize = 15;
const NAME_LIMIT: usize = 8;

/// A function of a PE editor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Help,
    Flags,
    Edit,
    /// Edit the image base. Hiew 8.69 added this for PE32+.
    ImageBase,
    Undo,
    Local,
    Update,
    Not,
    Restore,
    Add,
    ShiftRva,
    ShiftOffset,
    Clear,
    Delete,
    Up,
    Down,
}

/// The PE editor function that `key` runs in `bindings`.
fn pressed(bindings: &[Binding<AnalysisAction>], key: KeyEvent) -> Option<Action> {
    match modal_keys::action(bindings, key) {
        Some(Ok(AnalysisAction::PeEdit(action))) => Some(action),
        _ => None,
    }
}

pub(super) const fn pe(action: Action) -> AnalysisAction {
    AnalysisAction::PeEdit(action)
}

const HELP: Binding<AnalysisAction> = Binding::help_key(pe(Action::Help));

const LIST_BINDINGS: [Binding<AnalysisAction>; 5] = [
    HELP,
    Binding::new(3, "Edit", pe(Action::Edit)).documented("Edit the selected value"),
    Binding::new(4, "Undo", pe(Action::Undo)).documented("Restore the stored value of the row"),
    Binding::new(5, "Gl/Loc", pe(Action::Local)).documented("Show file or header-relative offsets"),
    Binding::new(9, "Update", pe(Action::Update)).documented("Keep the changed values"),
];

const BITS_BINDINGS: [Binding<AnalysisAction>; 4] = [
    HELP,
    Binding::new(2, "Not", pe(Action::Not)).documented("Invert the selected bit and advance"),
    Binding::new(3, "Undo", pe(Action::Restore)).documented("Restore the selected bit and advance"),
    Binding::new(9, "Update", pe(Action::Update)).documented("Keep the changed bits"),
];

/// The summary F2 and F3 bindings.
pub(super) fn summary_bindings(read_only: bool) -> [Binding<AnalysisAction>; 2] {
    [
        Binding::new(2, "Flags", pe(Action::Flags))
            .documented("Show the set bits of the header flags"),
        Binding::new(3, "Edit", pe(Action::Edit))
            .documented("Edit the PE header fields")
            .disabled_if(read_only, "The document is open read-only"),
    ]
}

/// The summary Alt+F5 binding (UX register HDR-24).
pub(super) fn image_base_binding(read_only: bool) -> Binding<AnalysisAction> {
    Binding::new(5, "ImBase", pe(Action::ImageBase))
        .modified(KeyModifiers::ALT)
        .documented("Edit the image base in the header")
        .disabled_if(read_only, "The document is open read-only")
}

/// The values that decide which ObjTbl functions are active.
#[derive(Clone, Copy, Default)]
pub(super) struct SectionRow {
    pub(super) rva: u32,
    pub(super) offset: u32,
    pub(super) flags: u32,
}

/// The ObjTbl bindings. HIEW 8.63 grays a function that has nothing to act on.
pub(super) fn section_bindings(
    row: Option<SectionRow>,
    selected: usize,
    count: usize,
    changed: bool,
    read_only: bool,
) -> [Binding<AnalysisAction>; 11] {
    const READ_ONLY: &str = "The document is open read-only";
    let row_or = |reason| row.is_none().then_some(reason);
    let edit = |binding: Binding<AnalysisAction>, missing: Option<&'static str>| match missing {
        Some(reason) => binding.disabled_if(true, reason),
        None => binding.disabled_if(read_only, READ_ONLY),
    };
    let current = row.unwrap_or_default();
    [
        Binding::help_key(AnalysisAction::Help),
        Binding::new(2, "Flags", pe(Action::Flags))
            .documented("Show the attribute bits of the section")
            .disabled_if(current.flags == 0, "The selected section has no attributes"),
        edit(
            Binding::new(3, "Edit", pe(Action::Edit)).documented("Edit the selected header"),
            row_or("No section header is selected"),
        ),
        edit(
            Binding::new(4, "Add", pe(Action::Add))
                .documented("Append a header after the last section"),
            None,
        ),
        edit(
            Binding::new(5, "RVA", pe(Action::ShiftRva))
                .documented("Shift this and later section RVAs"),
            (current.rva == 0).then_some("The selected section has no RVA"),
        ),
        edit(
            Binding::new(6, "Offset", pe(Action::ShiftOffset))
                .documented("Shift this and later file offsets"),
            (current.offset == 0).then_some("The selected section has no file offset"),
        ),
        edit(
            Binding::new(7, "Clear", pe(Action::Clear)).documented("Fill the header with zeros"),
            row_or("No section header is selected"),
        ),
        edit(
            Binding::new(8, "Delete", pe(Action::Delete)).documented("Remove the header"),
            row_or("No section header is selected"),
        ),
        edit(
            Binding::new(9, "Update", pe(Action::Update))
                .documented("Keep the table in the edit; F9 in the view saves"),
            (!changed).then_some("The section table has not changed"),
        ),
        edit(
            Binding::new(11, "Up", pe(Action::Up)).documented("Move the header up"),
            (row.is_none() || selected == 0).then_some("The header is already first"),
        ),
        edit(
            Binding::new(12, "Down", pe(Action::Down)).documented("Move the header down"),
            (row.is_none() || selected + 1 >= count).then_some("The header is already last"),
        ),
    ]
}

/// What a PE editor shows over the summary or the ObjTbl.
pub(super) enum PeEdit {
    /// The summary flag panel. Any key closes it.
    SummaryFlags,
    /// The header list of summary F3.
    Header(Box<FieldList>),
    /// The DOS header list of OldHdr F3.
    Dos(Box<FieldList>),
    /// The RVA and the size of the selected data directory.
    Directory(Box<FieldList>),
    /// The ObjTbl working copy.
    Sections(Box<SectionEdit>),
}

impl PeEdit {
    /// The bindings of the shown overlay, or `None` when the page owns them.
    pub(super) fn overlay_bindings(&self) -> Option<&'static [Binding<AnalysisAction>]> {
        match self {
            Self::SummaryFlags => Some(&[]),
            Self::Header(list) | Self::Dos(list) | Self::Directory(list) => Some(list.bindings()),
            Self::Sections(edit) => match &edit.sub {
                None => None,
                Some(SectionDialog::Record(_, list)) => Some(list.bindings()),
                Some(_) => Some(&[]),
            },
        }
    }

    pub(super) fn help_topic(&self) -> HelpTopic {
        let list = match self {
            Self::Header(list) | Self::Dos(list) | Self::Directory(list) => Some(list),
            Self::Sections(edit) => match &edit.sub {
                Some(SectionDialog::Record(_, list)) => Some(list),
                _ => None,
            },
            Self::SummaryFlags => None,
        };
        match list.and_then(|list| list.editor.as_ref()) {
            Some(Editor::Bits { .. }) => HelpTopic::BitsEdit,
            _ if list.is_some() => HelpTopic::PeHeaderEdit,
            _ => HelpTopic::PeSections,
        }
    }

    pub(super) fn sections(&self) -> Option<&SectionEdit> {
        match self {
            Self::Sections(edit) => Some(edit),
            _ => None,
        }
    }

    /// The caret of an input field or the bits editor.
    pub(super) fn caret(&self) -> Option<CaretMode> {
        let list = match self {
            Self::Header(list) | Self::Dos(list) | Self::Directory(list) => list,
            Self::Sections(edit) => match &edit.sub {
                Some(SectionDialog::Shift(shift)) => {
                    return (!shift.invalid).then(|| shift.input.caret_mode());
                }
                Some(SectionDialog::Record(_, list)) => list,
                _ => return None,
            },
            Self::SummaryFlags => return None,
        };
        match list.editor.as_ref()? {
            Editor::Value {
                input,
                too_great: false,
                ..
            }
            | Editor::Name { input, .. } => Some(input.caret_mode()),
            Editor::Bits { .. } => Some(CaretMode::Edit),
            _ => None,
        }
    }
}

/// An editable list of header fields.
pub(super) struct FieldList {
    fields: Vec<PeField>,
    values: FieldValues,
    /// The file offset that local offsets count from.
    base: u64,
    local: bool,
    selected: usize,
    top: usize,
    editor: Option<Editor>,
}

enum Editor {
    Value {
        field: PeField,
        input: Field<char>,
        too_great: bool,
    },
    Name {
        field: PeField,
        input: Field<char>,
    },
    Bits {
        field: PeField,
        initial: u64,
        value: u64,
        cursor: usize,
        /// An ignored letter blanked the function bar.
        quiet: bool,
    },
    Picker {
        field: PeField,
        selected: usize,
    },
}

enum ListOutcome {
    Stay,
    Cancel,
    Update,
    /// Edit on the Checksum row calculates the image checksum.
    Checksum,
    /// Edit on a DOS size row calculates both size words.
    Sizes,
    /// The selected field lies past the end of a short file, which the DOS
    /// list shows as zero but never extends.
    PastEnd,
}

impl FieldList {
    fn new(fields: Vec<PeField>, values: FieldValues, base: u64) -> Self {
        Self {
            fields,
            values,
            base,
            local: false,
            selected: 0,
            top: 0,
            editor: None,
        }
    }

    fn bindings(&self) -> &'static [Binding<AnalysisAction>] {
        match &self.editor {
            None => &LIST_BINDINGS,
            Some(Editor::Bits { quiet: false, .. }) => &BITS_BINDINGS,
            Some(_) => &[],
        }
    }

    fn image_base(&self) -> Option<PeField> {
        self.fields
            .iter()
            .copied()
            .find(|field| field.label == "Image base")
    }

    /// Select the image base and open its value editor.
    fn edit_image_base(&mut self, screen: Rect) {
        let Some(field) = self.image_base() else {
            return;
        };
        self.selected = self
            .fields
            .iter()
            .position(|candidate| *candidate == field)
            .unwrap_or_default();
        self.scroll(screen);
        self.open_editor(false);
    }

    /// The stored and the new image base, when the list changes it.
    fn changed_image_base(&self) -> Option<(u64, u64)> {
        let field = self
            .image_base()
            .filter(|field| self.values.is_modified(*field))?;
        Some((self.values.original_value(field), self.values.value(field)))
    }

    fn selected_field(&self) -> Option<PeField> {
        self.fields.get(self.selected).copied()
    }

    /// Put the size words of an image of `length` bytes into both DOS size
    /// rows, as HIEW 8.63 does for Edit on either row.
    fn set_dos_sizes(&mut self, length: u64) -> Result<(), &'static str> {
        let (last, pages) = core_edit::dos_size_words(length)
            .ok_or("The file is too long for the DOS page count")?;
        let mut sizes = self
            .fields
            .iter()
            .copied()
            .filter(|field| field.kind == PeFieldKind::DosSize);
        let (Some(last_field), Some(pages_field)) = (sizes.next(), sizes.next()) else {
            return Err("The list has no DOS size rows");
        };
        if !self.values.is_stored(last_field) || !self.values.is_stored(pages_field) {
            return Err("The DOS size words lie past the end of the file");
        }
        let _ = self.values.set_value(last_field, u64::from(last));
        let _ = self.values.set_value(pages_field, u64::from(pages));
        Ok(())
    }

    fn visible(&self, screen: Rect) -> usize {
        list_rows(self.fields.len(), screen)
    }

    fn scroll(&mut self, screen: Rect) {
        let visible = self.visible(screen).max(1);
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + visible {
            self.top = self.selected + 1 - visible;
        }
        self.top = self.top.min(self.fields.len().saturating_sub(visible));
    }

    /// Open the value editor of the selected row. A row past the end of the
    /// file opens nothing.
    fn open_editor(&mut self, alternative: bool) -> bool {
        let Some(field) = self.selected_field() else {
            return true;
        };
        if !self.values.is_stored(field) {
            return false;
        }
        self.editor = Some(match field.kind {
            PeFieldKind::Name if alternative => {
                // HIEW 8.63 edits the first name byte as a number.
                let byte = PeField { width: 1, ..field };
                value_editor(byte, self.values.value(byte))
            }
            _ if alternative => value_editor(field, self.values.value(field)),
            PeFieldKind::Number | PeFieldKind::Checksum | PeFieldKind::DosSize => {
                value_editor(field, self.values.value(field))
            }
            PeFieldKind::Flags => {
                let value = self.values.value(field);
                Editor::Bits {
                    field,
                    initial: value,
                    value,
                    cursor: 0,
                    quiet: false,
                }
            }
            PeFieldKind::Machine | PeFieldKind::Subsystem | PeFieldKind::Choice(_) => {
                Editor::Picker { field, selected: 0 }
            }
            PeFieldKind::Name => {
                let mut input = Field::new(name_chars(self.values.bytes(field).unwrap_or(&[])));
                input.replace_on_next_input();
                Editor::Name { field, input }
            }
        });
        true
    }

    fn key(&mut self, key: KeyEvent, screen: Rect) -> ListOutcome {
        if self.editor.is_some() {
            self.editor_key(key);
            return ListOutcome::Stay;
        }
        let action = modal_keys::action(&LIST_BINDINGS, key).and_then(Result::ok);
        let page = self.visible(screen).max(1);
        let last = self.fields.len().saturating_sub(1);
        match (action, key.code, key.modifiers) {
            (Some(AnalysisAction::PeEdit(Action::Edit)), ..)
                if self
                    .selected_field()
                    .is_some_and(|field| field.kind == PeFieldKind::Checksum) =>
            {
                return ListOutcome::Checksum;
            }
            (Some(AnalysisAction::PeEdit(Action::Edit)), ..)
                if self
                    .selected_field()
                    .is_some_and(|field| field.kind == PeFieldKind::DosSize) =>
            {
                return ListOutcome::Sizes;
            }
            (Some(AnalysisAction::PeEdit(Action::Edit)), ..) => {
                if !self.open_editor(false) {
                    return ListOutcome::PastEnd;
                }
            }
            (_, KeyCode::F(3), KeyModifiers::ALT) => {
                if !self.open_editor(true) {
                    return ListOutcome::PastEnd;
                }
            }
            (Some(AnalysisAction::PeEdit(Action::Undo)), ..) => {
                if let Some(field) = self.selected_field() {
                    self.values.restore(field);
                }
            }
            (Some(AnalysisAction::PeEdit(Action::Local)), ..) => self.local = !self.local,
            (Some(AnalysisAction::PeEdit(Action::Update)), ..) => return ListOutcome::Update,
            (_, KeyCode::Esc, _) => return ListOutcome::Cancel,
            _ if is_control_char(key, 'c') => return ListOutcome::Cancel,
            (_, KeyCode::Up, KeyModifiers::NONE) => self.selected = self.selected.saturating_sub(1),
            (_, KeyCode::Down, KeyModifiers::NONE) => self.selected = (self.selected + 1).min(last),
            // HIEW 8.63 scrolls a page and selects the first or last
            // visible row.
            (_, KeyCode::PageUp, KeyModifiers::NONE) => {
                self.top = self.top.saturating_sub(page);
                self.selected = self.top;
            }
            (_, KeyCode::PageDown, KeyModifiers::NONE) => {
                self.top = (self.top + page).min(self.fields.len().saturating_sub(page));
                self.selected = (self.top + page - 1).min(last);
            }
            (_, KeyCode::Home, KeyModifiers::NONE) => self.selected = 0,
            (_, KeyCode::End, KeyModifiers::NONE) => self.selected = last,
            (_, KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                if !character.is_control() =>
            {
                // A typed character starts a new value, as in HIEW 8.63.
                let name = self
                    .selected_field()
                    .is_some_and(|field| field.kind == PeFieldKind::Name);
                if !self.open_editor(!name) {
                    return ListOutcome::PastEnd;
                }
                match &mut self.editor {
                    Some(Editor::Value { input, .. }) => {
                        input.reset(Vec::new(), 0);
                        if character.is_ascii_hexdigit() {
                            let _ = input.type_char(character.to_ascii_uppercase(), input_limit(8));
                        }
                    }
                    Some(Editor::Name { input, .. }) => {
                        input.reset(Vec::new(), 0);
                        if is_name_char(character) {
                            type_byte(input, character, NAME_LIMIT);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        self.scroll(screen);
        ListOutcome::Stay
    }

    fn editor_key(&mut self, key: KeyEvent) {
        let Some(editor) = self.editor.take() else {
            return;
        };
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let accept = (key.code == KeyCode::Enter && key.modifiers.is_empty())
            || pressed(&LIST_BINDINGS, key) == Some(Action::Update);
        self.editor = match editor {
            Editor::Value {
                field,
                mut input,
                too_great: true,
            } => {
                // Any key closes the alert and returns to the value.
                let value = parse_hex(&input.text(), field.width > 4);
                input.set(format_value(field, value).chars().collect());
                input.replace_on_next_input();
                Some(Editor::Value {
                    field,
                    input,
                    too_great: false,
                })
            }
            Editor::Value { .. }
            | Editor::Name { .. }
            | Editor::Bits { .. }
            | Editor::Picker { .. }
                if cancel =>
            {
                None
            }
            Editor::Value {
                field,
                mut input,
                too_great,
            } => {
                if accept {
                    let value = parse_hex(&input.text(), field.width > 4);
                    if value > field.maximum() {
                        Some(Editor::Value {
                            field,
                            input,
                            too_great: true,
                        })
                    } else {
                        let _ = self.values.set_value(field, value);
                        None
                    }
                } else {
                    edit_text(&mut input, key, input_limit(field.width), |character| {
                        character
                            .is_ascii_hexdigit()
                            .then(|| character.to_ascii_uppercase())
                    });
                    Some(Editor::Value {
                        field,
                        input,
                        too_great,
                    })
                }
            }
            Editor::Name { field, mut input } => {
                if accept {
                    let mut bytes = [0; 8];
                    for (byte, character) in bytes.iter_mut().zip(input.values()) {
                        *byte = u8::try_from(u32::from(*character)).unwrap_or(b'?');
                    }
                    let _ = self
                        .values
                        .set_bytes(field, &bytes[..usize::from(field.width)]);
                    None
                } else {
                    edit_text(&mut input, key, NAME_LIMIT, |character| {
                        is_name_char(character).then_some(character)
                    });
                    Some(Editor::Name { field, input })
                }
            }
            Editor::Bits {
                field,
                initial,
                mut value,
                mut cursor,
                ..
            } => {
                if accept {
                    let _ = self.values.set_value(field, value);
                    None
                } else {
                    let known = bits_key(key, field, initial, &mut value, &mut cursor);
                    // HIEW 8.63 blanks the function bar after a letter; other
                    // digits leave it.
                    let quiet = !known
                        && (key.modifiers - KeyModifiers::SHIFT).is_empty()
                        && matches!(key.code, KeyCode::Char(letter) if letter.is_ascii_alphabetic());
                    Some(Editor::Bits {
                        field,
                        initial,
                        value,
                        cursor,
                        quiet,
                    })
                }
            }
            Editor::Picker {
                field,
                mut selected,
            } => {
                let names = picker_names(field.kind);
                let last = names.len().saturating_sub(1);
                match key.code {
                    KeyCode::Enter if key.modifiers.is_empty() => {
                        if let Some((code, _)) = names.get(selected) {
                            let _ = self.values.set_value(field, u64::from(*code));
                        }
                        return;
                    }
                    KeyCode::Up => selected = selected.saturating_sub(1),
                    KeyCode::Down => selected = (selected + 1).min(last),
                    KeyCode::PageUp => selected = selected.saturating_sub(16),
                    KeyCode::PageDown => selected = (selected + 16).min(last),
                    KeyCode::Home => selected = 0,
                    KeyCode::End => selected = last,
                    _ => {}
                }
                Some(Editor::Picker { field, selected })
            }
        };
    }

    fn row_text(&self, field: PeField) -> String {
        let offset = if self.local {
            field.offset.get().wrapping_sub(self.base)
        } else {
            field.offset.get()
        };
        format!(
            "{:08X}: {:<37}{}",
            offset & 0xffff_ffff,
            field.label,
            self.value_text(field)
        )
    }

    fn value_text(&self, field: PeField) -> String {
        let value = self.values.value(field);
        match field.kind {
            PeFieldKind::Name => {
                let bytes = self.values.bytes(field).unwrap_or(&[]);
                file_text(bytes.split(|&byte| byte == 0).next().unwrap_or_default())
            }
            PeFieldKind::Machine => format!("{value:04X}/{}", known_name(&MACHINES, value)),
            PeFieldKind::Subsystem => format!("{value:04X}/{}", known_name(&SUBSYSTEMS, value)),
            PeFieldKind::Choice(_) => {
                let name = known_name(picker_names(field.kind), value);
                if field.width == 1 {
                    format!("{value:02X}/{name}")
                } else {
                    format!("{value:04X}/{name}")
                }
            }
            _ => match field.width {
                1 => format!("{value:02X}/{value}"),
                2 => format!("{value:04X}/{value}"),
                4 => format!("{value:08X}/{value}"),
                _ => format!("{:08X}`{:08X}", value >> 32, value & 0xffff_ffff),
            },
        }
    }

    fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let height = (self.fields.len() as u16)
            .saturating_add(4)
            .min(area.height.saturating_sub(4));
        let body = dimmed_dialog_layout(frame, area, LIST_WIDTH, height, "", LIST).content;
        let visible = usize::from(body.height);
        if visible == 0 || body.width < 3 {
            return;
        }
        let mut top = self.top.min(self.fields.len().saturating_sub(visible));
        if self.selected < top {
            top = self.selected;
        } else if self.selected >= top + visible {
            top = self.selected + 1 - visible;
        }
        let mut selected_y = body.y;
        for (row, field) in self.fields.iter().skip(top).take(visible).enumerate() {
            let index = top + row;
            let y = body.y + row as u16;
            let changed = self.values.is_modified(*field);
            let style = match (index == self.selected, changed) {
                (true, false) => FOCUSED_ROW,
                (true, true) => FOCUSED_CHANGED,
                (false, false) => LIST_ROW,
                (false, true) => LIST_CHANGED,
            };
            if index == self.selected {
                selected_y = y;
            }
            // HIEW 8.63 keeps the last cell of the row blank, so a long
            // name stops a cell early.
            let text: String = self
                .row_text(*field)
                .chars()
                .take(usize::from(body.width.saturating_sub(3)))
                .collect();
            frame.render_widget(
                Paragraph::new(text).style(style),
                Rect::new(body.x + 1, y, body.width - 2, 1),
            );
        }
        match &self.editor {
            None => {}
            Some(Editor::Value {
                field,
                input,
                too_great,
            }) => {
                if *too_great {
                    render_compact_alert(frame, area, "Number too great");
                } else {
                    let cells = if field.width > 4 { 22 } else { 11 };
                    render_value_editor(frame, area, selected_y, field.label, input, cells);
                }
            }
            Some(Editor::Name { field, input }) => {
                render_value_editor(frame, area, selected_y, field.label, input, 8);
            }
            Some(Editor::Bits {
                field,
                initial,
                value,
                cursor,
                ..
            }) => render_bits(frame, area, selected_y, *field, (*initial, *value), *cursor),
            Some(Editor::Picker { field, selected }) => {
                render_picker(frame, area, picker_names(field.kind), *selected);
            }
        }
    }
}

/// A name list of a header list row: the legacy name list frame with a
/// dimmed shadow and rows of one width. HIEW 8.63 draws the frame 20 cells
/// wide, or four cells wider than the longest name.
fn render_picker(
    frame: &mut Frame<'_>,
    area: Rect,
    names: &[(u16, &'static str)],
    selected: usize,
) {
    let longest = names
        .iter()
        .map(|(_, name)| name.chars().count())
        .max()
        .unwrap_or(0);
    let width = u16::try_from(longest.saturating_add(4))
        .unwrap_or(u16::MAX)
        .max(20);
    // The surface keeps two cells on each side for the inset frame.
    let surface = popup(area, width.saturating_add(4), area.height.saturating_sub(4));
    let body = dimmed_dialog_at(frame, area, surface, "", HEADER).content;
    let visible = usize::from(body.height);
    let first = selected.saturating_sub(visible.saturating_sub(1));
    for (row, (_, name)) in names.iter().skip(first).take(visible).enumerate() {
        let style = if first + row == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        frame.render_widget(
            Paragraph::new(*name).style(style),
            Rect::new(
                body.x.saturating_add(1),
                body.y + row as u16,
                body.width.saturating_sub(2),
                1,
            ),
        );
    }
}

fn value_editor(field: PeField, value: u64) -> Editor {
    let mut input = Field::new(format_value(field, value).chars().collect());
    input.replace_on_next_input();
    Editor::Value {
        field,
        input,
        too_great: false,
    }
}

fn format_value(field: PeField, value: u64) -> String {
    if field.width > 4 {
        format!("{value:016X}")
    } else {
        format!("{value:08X}")
    }
}

const fn input_limit(width: u8) -> usize {
    if width > 4 { 22 } else { 11 }
}

/// Read bare hexadecimal digits; HIEW 8.63 saturates at the editor width.
fn parse_hex(text: &str, wide: bool) -> u64 {
    let most = if wide { u64::MAX } else { u64::from(u32::MAX) };
    text.chars()
        .filter_map(|character| character.to_digit(16))
        .try_fold(0_u64, |value, digit| {
            value
                .checked_mul(16)
                .and_then(|value| value.checked_add(u64::from(digit)))
                .filter(|value| *value <= most)
        })
        .unwrap_or(most)
}

fn edit_text(
    input: &mut Field<char>,
    key: KeyEvent,
    limit: usize,
    accept: impl Fn(char) -> Option<char>,
) {
    if input.edits(key) {
        return;
    }
    if let KeyCode::Char(character) = key.code
        && matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT)
        && let Some(character) = accept(character)
    {
        type_byte(input, character, limit);
    }
}

/// Type a character of a field that has one character for each byte.
fn type_byte(input: &mut Field<char>, character: char, limit: usize) {
    let _ = input.put(vec![character], limit, |_| 1);
}

fn is_name_char(character: char) -> bool {
    character.is_ascii_graphic() || character == ' '
}

/// The bytes of a section name up to the first zero, each as the character with
/// its number. [`render_field`] draws them.
fn name_chars(bytes: &[u8]) -> Vec<char> {
    bytes
        .iter()
        .take_while(|byte| **byte != 0)
        .map(|byte| char::from(*byte))
        .collect()
}

fn known_name(names: &[(u16, &str)], value: u64) -> String {
    names
        .iter()
        .find(|(code, _)| u64::from(*code) == value)
        .map_or_else(|| format!("({value})"), |(_, name)| (*name).to_owned())
}

fn picker_names(kind: PeFieldKind) -> &'static [(u16, &'static str)] {
    match kind {
        PeFieldKind::Subsystem => &SUBSYSTEMS,
        PeFieldKind::Choice(choice) => match choice {
            Choice::ElfClass => &ELF_CLASSES,
            Choice::ElfData => &ELF_ENCODINGS,
            Choice::ElfType => &ELF_TYPES,
            Choice::ElfMachine => &ELF_MACHINES,
            Choice::LinearCpu => &LINEAR_CPUS,
            Choice::LinearOs | Choice::NeOs => &OS_TYPES,
            Choice::NetwareType => &NETWARE_TYPES,
        },
        _ => &MACHINES,
    }
}

// The name lists of the ELF, NE, LE, LX and NetWare header lists of HIEW
// 8.63, in its order.
const ELF_CLASSES: [(u16, &str); 3] = [(0, "Invalid"), (1, "32-bit"), (2, "64-bit")];
const ELF_ENCODINGS: [(u16, &str); 3] = [(0, "Invalid"), (1, "Little endian"), (2, "Big endian")];
const ELF_TYPES: [(u16, &str); 5] = [
    (0, "None"),
    (1, "Relocatable"),
    (2, "Executable"),
    (3, "Shared object"),
    (4, "Core"),
];
const ELF_MACHINES: [(u16, &str); 4] = [(0, "None"), (3, "Intel 386"), (40, "ARM"), (62, "x86-64")];
const LINEAR_CPUS: [(u16, &str); 9] = [
    (0x01, "80286"),
    (0x02, "80386"),
    (0x03, "80486"),
    (0x04, "Pentium"),
    (0x20, "i860"),
    (0x21, "i860xp"),
    (0x40, "MIPS-I"),
    (0x41, "MIPS-II"),
    (0x42, "MIPS-III"),
];
const OS_TYPES: [(u16, &str); 4] = [
    (1, "OS/2"),
    (2, "Windows"),
    (3, "MS-DOS 4.x"),
    (4, "Windows386"),
];
const NETWARE_TYPES: [(u16, &str); 11] = [
    (0, "Generic NLM"),
    (1, "LAN driver"),
    (2, "Disk driver"),
    (3, "Name space support"),
    (4, "Utility"),
    (5, "Mirrored server link"),
    (6, "OS NLM"),
    (7, "Page high OS NLM"),
    (8, "Host adapter module"),
    (9, "Custom device module"),
    (10, "OS reserved"),
];

/// Apply a bits editor key; false for a key that the editor ignores.
fn bits_key(
    key: KeyEvent,
    field: PeField,
    initial: u64,
    value: &mut u64,
    cursor: &mut usize,
) -> bool {
    let bits = usize::from(field.width) * 8;
    if bits == 0 || bits > 64 {
        return false;
    }
    let last = bits - 1;
    let mask = |cursor: usize| 1_u64 << (last - cursor);
    match modal_keys::action(&BITS_BINDINGS, key).and_then(Result::ok) {
        Some(AnalysisAction::PeEdit(Action::Not)) => {
            *value ^= mask(*cursor);
            *cursor = (*cursor + 1).min(last);
            return true;
        }
        Some(AnalysisAction::PeEdit(Action::Restore)) => {
            let bit = mask(*cursor);
            *value = (*value & !bit) | (initial & bit);
            *cursor = (*cursor + 1).min(last);
            return true;
        }
        Some(_) => return true,
        None => {}
    }
    if !key.modifiers.is_empty() {
        return false;
    }
    match key.code {
        KeyCode::Left => *cursor = cursor.saturating_sub(1),
        KeyCode::Right => *cursor = (*cursor + 1).min(last),
        KeyCode::Home => *cursor = 0,
        KeyCode::End => *cursor = last,
        KeyCode::Backspace if *cursor > 0 => {
            *cursor -= 1;
            let bit = mask(*cursor);
            *value = (*value & !bit) | (initial & bit);
        }
        KeyCode::Char(digit @ ('0' | '1')) => {
            let bit = mask(*cursor);
            *value = (*value & !bit) | if digit == '1' { bit } else { 0 };
            *cursor = (*cursor + 1).min(last);
        }
        _ => return false,
    }
    true
}

/// The content rows of a list with `count` rows on a `screen`.
fn list_rows(count: usize, screen: Rect) -> usize {
    count.min(usize::from(screen.height.saturating_sub(8)))
}

/// The top row of a one-line editor that HIEW 8.63 keeps off the selected row.
fn editor_y(area: Rect, selected_y: u16) -> u16 {
    let spare = area.height.saturating_sub(EDITOR_HEIGHT);
    let middle = area.y + spare / 2 + u16::from(spare % 2 == 1);
    if !(middle..=middle + EDITOR_HEIGHT).contains(&selected_y) {
        middle
    } else if selected_y <= area.y + area.height / 2 {
        selected_y + 1
    } else {
        selected_y.saturating_sub(EDITOR_HEIGHT + 1)
    }
}

/// Draw a field with one cell for each byte, with the glyph of Hex.
fn render_field(frame: &mut Frame<'_>, field: Rect, input: &Field<char>) {
    let glyph = |&character: &char| {
        u8::try_from(u32::from(character)).map_or(character, codepage::pc_glyph)
    };
    let width = usize::from(field.width);
    let line: String = input
        .values()
        .iter()
        .map(glyph)
        .chain(std::iter::repeat('░'))
        .take(width)
        .collect();
    frame.render_widget(Paragraph::new(line).style(ACTIVE_SEARCH_FIELD), field);
    let caret = u16::try_from(input.caret()).unwrap_or(u16::MAX);
    frame.set_cursor_position((field.x.saturating_add(caret.min(field.width)), field.y));
}

fn render_value_editor(
    frame: &mut Frame<'_>,
    area: Rect,
    selected_y: u16,
    label: &str,
    input: &Field<char>,
    cells: u16,
) {
    let x = area.x + area.width.saturating_sub(LIST_WIDTH) / 2;
    let surface = Rect::new(
        x,
        editor_y(area, selected_y),
        LIST_WIDTH.min(area.width),
        EDITOR_HEIGHT,
    );
    let body = dimmed_dialog_at(frame, area, surface, "", PANEL).content;
    if body.height == 0 || body.width < 48 + cells.min(22) {
        return;
    }
    let label_x = body.x + body.width.saturating_sub(label.len() as u16) / 2;
    frame.render_widget(
        Paragraph::new(label).style(PANEL),
        Rect::new(label_x, body.y, label.len() as u16, 1),
    );
    render_field(frame, Rect::new(body.x + 48, body.y, cells, 1), input);
}

fn render_bits(
    frame: &mut Frame<'_>,
    area: Rect,
    selected_y: u16,
    field: PeField,
    (initial, value): (u64, u64),
    cursor: usize,
) {
    let x = area.x + area.width.saturating_sub(BITS_WIDTH) / 2;
    let surface = Rect::new(
        x,
        editor_y(area, selected_y),
        BITS_WIDTH.min(area.width),
        EDITOR_HEIGHT,
    );
    let body = dimmed_dialog_at(frame, area, surface, "", PANEL).content;
    let bytes = usize::from(field.width).clamp(1, 4);
    let bits = bytes * 8;
    let group_cells = (bits + bytes - 1) as u16;
    if body.height == 0 || body.width < 36 + 3 + 8 {
        return;
    }
    // Bits and hex digits that differ from the stored value are bright.
    let style = |changed: bool| if changed { BITS_CHANGED } else { PANEL };
    let mut spans = Vec::with_capacity(bits + bytes + 3 + bytes * 2);
    for bit in 0..bits {
        if bit > 0 && bit % 8 == 0 {
            spans.push(Span::styled(" ", PANEL));
        }
        let mask = 1_u64 << (bits - 1 - bit);
        let text = if value & mask == 0 { "0" } else { "1" };
        spans.push(Span::styled(text, style((value ^ initial) & mask != 0)));
    }
    spans.push(Span::styled(" ▌ ", PANEL));
    for digit in 0..bytes * 2 {
        let shift = 4 * (bytes * 2 - 1 - digit);
        let nibble = (value >> shift) & 0xf;
        let changed = nibble != (initial >> shift) & 0xf;
        spans.push(Span::styled(format!("{nibble:X}"), style(changed)));
    }
    let start = body.x + 36 - group_cells;
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(PANEL),
        Rect::new(start, body.y, body.width - (start - body.x), 1),
    );
    let column = u16::try_from(cursor + cursor / 8).unwrap_or(0);
    frame.set_cursor_position((start + column, body.y));
}

/// The ObjTbl working copy and the dialog over it.
pub(super) struct SectionEdit {
    pub(super) table: SectionTable,
    sub: Option<SectionDialog>,
    /// An action changed the table, even if later actions restored it.
    touched: bool,
    /// F8 removed a row; HIEW 8.63 then shows no `Offset out` label.
    deleted: bool,
}

pub(super) struct ShiftInput {
    offset: bool,
    input: Field<char>,
    invalid: bool,
}

enum SectionDialog {
    Flags,
    Record(usize, Box<FieldList>),
    Shift(ShiftInput),
    /// Escape asks whether to keep the changed table; Enter asks before
    /// it follows the selected row.
    Keep {
        follow: bool,
    },
    /// Add asks whether to grow the header area for another header.
    Expand,
    /// No header fits and the header area cannot grow.
    Full,
}

impl SectionEdit {
    /// HIEW 8.63 keeps Update available and asks before leaving once any
    /// action has changed the table.
    pub(super) fn is_touched(&self) -> bool {
        self.touched || self.table.is_changed()
    }

    /// Whether F8 has removed a row since ObjTbl opened.
    pub(super) const fn deleted(&self) -> bool {
        self.deleted
    }

    pub(super) fn row(&self, index: usize) -> Option<SectionRow> {
        let entry = self.table.entry(index)?;
        let dword = |at: usize| {
            u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]])
        };
        Some(SectionRow {
            rva: dword(12),
            offset: dword(20),
            flags: dword(36),
        })
    }

    /// The whole name in a row of the working copy.
    pub(super) fn name(&self, index: usize) -> Option<String> {
        let entry = self.table.entry(index)?;
        Some(file_text(entry[..8].split(|&byte| byte == 0).next()?))
    }

    /// The text of one ObjTbl row of the working copy.
    pub(super) fn row_text(&self, index: usize) -> Option<String> {
        let entry = self.table.entry(index)?;
        let dword = |at: usize| {
            u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]])
        };
        let name = self.name(index)?;
        Some(format!(
            "{:>5} {} {:08X} {:08X} {:08X} {:08X} {:08X}",
            index + 1,
            section_name(&name),
            dword(8),
            dword(12),
            dword(16),
            dword(20),
            dword(36)
        ))
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect, selected: usize) {
        match &self.sub {
            None => {}
            Some(SectionDialog::Flags) => {
                if let Some(row) = self.row(selected) {
                    render_section_flags(frame, area, row.flags);
                }
            }
            Some(SectionDialog::Record(_, list)) => list.render(frame, area),
            Some(SectionDialog::Shift(shift)) => {
                let title = if shift.offset {
                    " Shift Offset "
                } else {
                    " Shift RVA "
                };
                let body = dimmed_dialog_layout(
                    frame,
                    area,
                    SHIFT_WIDTH,
                    EDITOR_HEIGHT,
                    Line::from(title).centered(),
                    PANEL,
                )
                .content;
                if shift.invalid {
                    render_compact_alert(frame, area, "Invalid number");
                } else if body.height > 0 && body.width > 2 {
                    render_field(
                        frame,
                        Rect::new(body.x + 1, body.y, body.width - 2, 1),
                        &shift.input,
                    );
                }
            }
            Some(SectionDialog::Keep { .. }) => {
                render_dimmed_question(frame, area, "Keep the changed section table ?");
            }
            Some(SectionDialog::Expand) => render_dimmed_question(frame, area, "Expand the header"),
            Some(SectionDialog::Full) => {
                render_compact_alert(frame, area, "No room for another section header");
            }
        }
    }
}

/// Parse a signed hexadecimal shift, such as `-3000` or `+1000`.
fn parse_shift(text: &str) -> Option<i64> {
    let (negative, digits) = match text.trim().as_bytes().first() {
        Some(b'-') => (true, &text.trim()[1..]),
        Some(b'+') => (false, &text.trim()[1..]),
        _ => (false, text.trim()),
    };
    if digits.is_empty()
        || !digits
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return None;
    }
    let value = i64::from_str_radix(digits, 16).ok()?;
    Some(if negative { -value } else { value })
}

const CHARACTERISTICS: [&str; 16] = [
    "Relocations stripped",
    "Executable",
    "Line numbers stripped",
    "Symbols stripped",
    "Agressively trim set",
    "Handle >2Gb addresses",
    "",
    "Bytes reversed lo",
    "32 bit machine",
    "Debug stripped",
    "Patch on removable",
    "Patch on net",
    "System",
    "DLL",
    "Uniprocessor only",
    "Bytes reversed hi",
];

/// DLL characteristics from bit 6 up; HIEW 8.63 lists no lower bit.
const DLL_FLAGS: [&str; 10] = [
    "Dynamic base",
    "Force integrity",
    "NX compatible",
    "No isolation",
    "No SEH",
    "No bind",
    "",
    "WDM driver",
    "",
    "Terminal Server aware",
];

const SECTION_HIGH: [(u32, &str); 13] = [
    (0x8000_0000, "Writeable"),
    (0x4000_0000, "Readable"),
    (0x2000_0000, "Executable"),
    (0x1000_0000, "Shareable"),
    (0x0800_0000, "Not pageable"),
    (0x0400_0000, "Not cachable"),
    (0x0200_0000, "Discarded"),
    (0x0100_0000, "Extended relocs"),
    (0x00f0_0000, "unused"),
    (0x0008_0000, "Preload"),
    (0x0004_0000, "Locked"),
    (0x0002_0000, "Purgeable"),
    (0x0001_0000, "Sysheap"),
];

const SECTION_LOW: [&str; 16] = [
    "Dsect",
    "Noload",
    "Group",
    "No pad",
    "Copy",
    "Code",
    "Initialized",
    "Uninitialized",
    "Other",
    "Comments",
    "Over",
    "Remove",
    "Comdat",
    "",
    "Protected",
    "GPrel",
];

/// The rows of the summary flag panel: COFF characteristics on the left,
/// DLL characteristics and the loader flags on the right.
fn header_flag_rows(characteristics: u16, dll: u16, loader: u32) -> (Vec<String>, Vec<String>) {
    let mut left = vec![format!("{characteristics:04X} =Characteristics")];
    for bit in (0..16).rev() {
        let mask = 1_u16 << bit;
        if characteristics & mask != 0 {
            left.push(format!("{mask:04X}:{}", CHARACTERISTICS[bit]));
        }
    }
    let mut right = vec![format!("{dll:04X} =DLL flag")];
    for bit in (6..16).rev() {
        let mask = 1_u16 << bit;
        if dll & mask != 0 {
            right.push(format!("{mask:04X}:{}", DLL_FLAGS[bit - 6]));
        }
    }
    right.push(String::new());
    right.push(format!("{loader:08X} =Loader flag"));
    (left, right)
}

fn section_flag_rows(flags: u32) -> (Vec<String>, Vec<String>) {
    let left = SECTION_HIGH
        .iter()
        .filter(|(mask, _)| flags & mask != 0)
        .map(|(mask, name)| format!("{mask:08X}:{name}"))
        .collect();
    let right = (0..16)
        .rev()
        .filter(|bit| flags & (1 << bit) != 0)
        .map(|bit| format!("{:08X}:{}", 1_u32 << bit, SECTION_LOW[bit]))
        .collect();
    (left, right)
}

fn render_flag_columns(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    column: u16,
    (left, right): (Vec<String>, Vec<String>),
) {
    let rows = left.len().max(right.len()) as u16;
    let body = dimmed_dialog_layout(frame, area, width, rows + 4, "", PANEL).content;
    if body.width < column * 2 + 3 {
        return;
    }
    for row in 0..body.height.min(rows) {
        let y = body.y + row;
        let text = |list: &Vec<String>| list.get(usize::from(row)).cloned().unwrap_or_default();
        frame.render_widget(
            Paragraph::new(text(&left)).style(PANEL),
            Rect::new(body.x + 1, y, column, 1),
        );
        frame.render_widget(
            Paragraph::new("│").style(PANEL),
            Rect::new(body.x + column + 1, y, 1, 1),
        );
        frame.render_widget(
            Paragraph::new(text(&right)).style(PANEL),
            Rect::new(body.x + column + 3, y, column, 1),
        );
    }
}

/// Draw the summary F2 panel over the summary.
fn render_summary_flags(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    // F2 is gray over a tolerant reading unless all three values are valid.
    let value = |name: &str| {
        crate::terminal::header_cells::cell(image, name)
            .and_then(|value| value.value())
            .unwrap_or_default()
    };
    let rows = header_flag_rows(
        value("COFF.Characteristics") as u16,
        value("Optional.DllCharacteristics") as u16,
        value("Optional.LoaderFlags") as u32,
    );
    render_flag_columns(frame, area, 65, 28, rows);
}

/// One row of HIEW's field list: the file offset, the name and the value as
/// `hex/decimal` by the field's width, or `hi`lo` for eight bytes.
pub(super) fn field_row(field: &HeaderFieldView<'_>) -> String {
    let value = match field.value {
        HeaderFieldValue::Number(value) => match field.range.len {
            1 => format!("{value:02X}/{value}"),
            2 => format!("{value:04X}/{value}"),
            4 => format!("{value:08X}/{value}"),
            8 => format!("{:08X}`{:08X}", value >> 32, value & 0xffff_ffff),
            _ => format!("{value:X}"),
        },
        // A name padded with zeros reads as text; anything else stays hex,
        // so bytes after the terminator remain visible.
        HeaderFieldValue::Bytes(bytes) => {
            let end = bytes
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(bytes.len());
            let (text, padding) = bytes.split_at(end);
            if text
                .iter()
                .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
                && padding.iter().all(|byte| *byte == 0)
            {
                text.iter().map(|byte| char::from(*byte)).collect()
            } else {
                bytes.iter().map(|byte| format!("{byte:02X}")).collect()
            }
        }
    };
    // The value has 21 cells before the frame; a longer one ends in `►`.
    let value = if value.chars().count() > FIELD_VALUE_CELLS {
        let mut clipped: String = value.chars().take(FIELD_VALUE_CELLS - 1).collect();
        clipped.push('►');
        clipped
    } else {
        value
    };
    format!(
        "{:08X}: {:<37}{}",
        field.range.offset.get() & 0xffff_ffff,
        escaped_text(field.name)
            .chars()
            .take(36)
            .collect::<String>(),
        value
    )
}

const FIELD_VALUE_CELLS: usize = 21;

/// HIEW's magenta field list, as the PE and ELF F3 editors draw it, for
/// hiewbie's Fields page (UX register HDR-01). `row` returns the text of a
/// row by its index.
pub(super) fn render_field_list(
    frame: &mut Frame<'_>,
    area: Rect,
    count: usize,
    selected: usize,
    row: impl Fn(usize) -> Option<String>,
) {
    let height = u16::try_from(count)
        .unwrap_or(u16::MAX)
        .saturating_add(4)
        .min(area.height.saturating_sub(4));
    let body = dimmed_dialog_layout(frame, area, LIST_WIDTH, height, "", LIST).content;
    let visible = usize::from(body.height);
    if visible == 0 || body.width < 3 {
        return;
    }
    let top = selected.saturating_sub(visible - 1);
    for (line, index) in (top..count).take(visible).enumerate() {
        let style = if index == selected {
            FOCUSED_ROW
        } else {
            LIST_ROW
        };
        frame.render_widget(
            Paragraph::new(row(index).unwrap_or_default()).style(style),
            Rect::new(body.x + 1, body.y + line as u16, body.width - 2, 1),
        );
    }
}

pub(super) fn render_section_flags(frame: &mut Frame<'_>, area: Rect, flags: u32) {
    render_flag_columns(frame, area, 61, 26, section_flag_rows(flags));
}

/// Draw the PE editor over the summary or the ObjTbl.
pub(super) fn render_overlay(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    dialog: &AnalysisDialog,
) {
    match &dialog.pe_edit {
        None => {}
        Some(PeEdit::SummaryFlags) => render_summary_flags(frame, area, image),
        Some(PeEdit::Header(list) | PeEdit::Dos(list) | PeEdit::Directory(list)) => {
            list.render(frame, area);
        }
        Some(PeEdit::Sections(edit)) => edit.render(frame, area, dialog.selected),
    }
}

/// The header that a header list stages, for the status line.
fn header_name(format: BinaryFormat) -> &'static str {
    match format {
        BinaryFormat::Elf32 | BinaryFormat::Elf64 => "ELF header",
        BinaryFormat::MachO32 | BinaryFormat::MachO64 => "Mach-O header",
        BinaryFormat::Ne => "NE header",
        BinaryFormat::Le => "LE header",
        BinaryFormat::Lx => "LX header",
        BinaryFormat::Nlm | BinaryFormat::Lan | BinaryFormat::Dsk => "NetWare header",
        _ => "PE header",
    }
}

/// What the screen shows after a change is staged.
#[derive(Clone, Copy)]
enum Then {
    View,
    Window,
}

fn staged_message(what: &str, then: Then) -> String {
    match then {
        Then::View => format!("{what} staged | F9 saves | Esc discards"),
        // F9 has its own function in a header window, or none.
        Then::Window => format!("{what} staged | Close the header, then F9 saves"),
    }
}

/// How the analysis key handler continues after a PE editor saw a key.
pub(super) enum Flow {
    /// The page handles the key.
    Pass,
    /// The editor handled the key; keep the dialog.
    Keep,
    /// The editor closed the dialog.
    Close,
    /// Calculate the image checksum for the Checksum row.
    Checksum,
}

impl AnalysisDialog {
    /// Put a calculated checksum into the header list, as HIEW 8.63 does for
    /// Edit on the Checksum row. The value stays pending until Update.
    pub(in super::super) fn set_pe_checksum(&mut self, value: u32) -> bool {
        let Some(PeEdit::Header(list)) = &mut self.pe_edit else {
            return false;
        };
        let Some(field) = list.selected_field() else {
            return false;
        };
        field.kind == PeFieldKind::Checksum
            && list.values.set_value(field, u64::from(value)).is_ok()
    }
}

impl<S: ByteSource> Ui<S> {
    /// Run a summary or ObjTbl function of a PE image.
    pub(super) fn run_pe_action(&mut self, dialog: &mut AnalysisDialog, action: Action) {
        // HIEW's MZ window on a file without an executable header reads its
        // DOS header list from offset 0 (UX register FK-19).
        let raw = dialog.page == AnalysisPage::Overview
            && self.editor.executable().is_none()
            && self
                .page_image(AnalysisPage::Overview)
                .is_some_and(Executable::is_raw_dos_header);
        // A DOS program's MZ window lists the header of the selected image
        // or overlay. A tolerant reading of its rejected newer header
        // (HDR-05) takes the window's place, and OldHdr opens it.
        let inspected = self.editor.header_inspection().is_some();
        let program = match dialog.page {
            AnalysisPage::Overview => !inspected,
            AnalysisPage::DosStubHeader => inspected,
            _ => false,
        };
        let program = program
            .then(|| self.editor.executable())
            .flatten()
            .filter(|image| image.format == BinaryFormat::Mz && image.dos.is_some())
            .map(|image| {
                let overlays = image.dos_overlays();
                dialog
                    .selected
                    .checked_sub(1)
                    .and_then(|index| overlays.get(index))
                    .map_or(image.slice.offset, |overlay| overlay.range.offset)
            });
        if dialog.page == AnalysisPage::DosStubHeader || raw || program.is_some() {
            if action != Action::Edit {
                return;
            }
            let start = if raw {
                Some(FileOffset::new(0))
            } else if program.is_some() {
                program
            } else {
                self.page_image(AnalysisPage::DosStubHeader)
                    .and_then(|image| image.dos_stub)
                    .map(|stub| stub.start)
            };
            let Some(start) = start else {
                return;
            };
            match self.editor.dos_header_values(start) {
                Ok((fields, values)) => {
                    dialog.pe_edit = Some(PeEdit::Dos(Box::new(FieldList::new(
                        fields,
                        values,
                        start.get(),
                    ))));
                    self.file_access = FileAccess::Write;
                }
                Err(error) => self.notice(error.to_string()),
            }
            return;
        }
        let listed = !inspected
            && self.editor.executable().is_some_and(|image| {
                !matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
            });
        if dialog.page == AnalysisPage::Overview && listed {
            // The ELF, Mach-O, NE, LE, LX and NetWare windows open their
            // header list.
            if action == Action::Edit {
                match self.editor.format_header_values() {
                    Ok((fields, values)) => {
                        let base = fields.first().map_or(0, |field| field.offset.get());
                        dialog.pe_edit = Some(PeEdit::Header(Box::new(FieldList::new(
                            fields, values, base,
                        ))));
                        self.file_access = FileAccess::Write;
                    }
                    Err(error) => self.notice(error.to_string()),
                }
            }
            return;
        }
        if dialog.page == AnalysisPage::Overview {
            match action {
                Action::Flags => dialog.pe_edit = Some(PeEdit::SummaryFlags),
                Action::Edit | Action::ImageBase => match self.editor.pe_header_values() {
                    Ok((fields, values)) => {
                        let base = fields.first().map_or(0, |field| field.offset.get());
                        let mut list = FieldList::new(fields, values, base);
                        if action == Action::ImageBase {
                            list.edit_image_base(self.viewport_area);
                        }
                        dialog.pe_edit = Some(PeEdit::Header(Box::new(list)));
                        self.file_access = FileAccess::Write;
                    }
                    Err(error) => self.notice(error.to_string()),
                },
                _ => {}
            }
            return;
        }
        if dialog.page == AnalysisPage::PeDirectories {
            self.run_directory_action(dialog, action);
            return;
        }
        if dialog.page != AnalysisPage::Regions {
            return;
        }
        if !matches!(dialog.pe_edit, Some(PeEdit::Sections(_))) {
            match self.editor.pe_section_table() {
                Ok(table) => {
                    dialog.pe_edit = Some(PeEdit::Sections(Box::new(SectionEdit {
                        table,
                        sub: None,
                        touched: false,
                        deleted: false,
                    })));
                }
                Err(error) => {
                    self.notice(error.to_string());
                    return;
                }
            }
        }
        let Some(PeEdit::Sections(edit)) = &mut dialog.pe_edit else {
            return;
        };
        let selected = dialog.selected;
        let result = match action {
            Action::Flags => {
                edit.sub = Some(SectionDialog::Flags);
                Ok(())
            }
            Action::Edit => {
                match edit.table.record(selected) {
                    Ok((fields, values)) => {
                        let base = edit.table.entry_offset(selected).get();
                        edit.sub = Some(SectionDialog::Record(
                            selected,
                            Box::new(FieldList::new(fields, values, base)),
                        ));
                        self.file_access = FileAccess::Write;
                    }
                    Err(error) => self.notice(error.to_string()),
                }
                Ok(())
            }
            Action::Add => match edit.table.add() {
                Ok(index) => {
                    dialog.selected = index;
                    Ok(())
                }
                Err(_) => {
                    // HIEW 8.63 offers to grow the header area.
                    edit.sub = Some(if edit.table.can_expand() {
                        SectionDialog::Expand
                    } else {
                        SectionDialog::Full
                    });
                    Ok(())
                }
            },
            Action::ShiftRva | Action::ShiftOffset => {
                let mut input = Field::new("+0".chars().collect());
                input.replace_on_next_input();
                edit.sub = Some(SectionDialog::Shift(ShiftInput {
                    offset: action == Action::ShiftOffset,
                    input,
                    invalid: false,
                }));
                Ok(())
            }
            Action::Clear => edit.table.clear(selected),
            Action::Delete => edit.table.delete(selected).map(|()| {
                edit.deleted = true;
                dialog.selected = selected.min(edit.table.len().saturating_sub(1));
            }),
            Action::Up => edit
                .table
                .move_up(selected)
                .map(|row| dialog.selected = row),
            Action::Down => edit
                .table
                .move_down(selected)
                .map(|row| dialog.selected = row),
            Action::Update => {
                let review = edit.table.review();
                let _ = self.stage_section_table(dialog, review);
                return;
            }
            Action::Help
            | Action::ImageBase
            | Action::Undo
            | Action::Local
            | Action::Not
            | Action::Restore => Ok(()),
        };
        match result {
            Ok(()) => {
                edit.touched |= matches!(
                    action,
                    Action::Add | Action::Clear | Action::Delete | Action::Up | Action::Down
                ) && edit.sub.is_none();
            }
            Err(error) => self.notice(error.message()),
        }
    }

    /// F3 opens the RVA and the size of the selected directory, F7 fills both
    /// with zeros.
    fn run_directory_action(&mut self, dialog: &mut AnalysisDialog, action: Action) {
        let Some(index) = self
            .editor
            .executable()
            .and_then(|image| image.pe_directories().nth(dialog.selected))
            .map(|row| row.index)
        else {
            return;
        };
        let (fields, mut values) = match self.editor.pe_directory_values(index) {
            Ok(read) => read,
            Err(error) => {
                self.notice(error.to_string());
                return;
            }
        };
        match action {
            Action::Edit => {
                let base = fields.first().map_or(0, |field| field.offset.get());
                dialog.pe_edit = Some(PeEdit::Directory(Box::new(FieldList::new(
                    fields, values, base,
                ))));
                self.file_access = FileAccess::Write;
            }
            Action::Clear => {
                let review = fields
                    .iter()
                    .try_for_each(|field| values.set_value(*field, 0))
                    .and_then(|()| values.review());
                self.stage_directory(dialog, review);
            }
            _ => {}
        }
    }

    /// Stage a changed directory and keep the table with its new values, as
    /// HIEW 8.63 does after it writes them.
    fn stage_directory(&mut self, dialog: &mut AnalysisDialog, review: Result<PeReview, Error>) {
        dialog.pe_edit = None;
        let selected = dialog.selected;
        let name = self
            .editor
            .executable()
            .and_then(|image| image.pe_directories().nth(selected))
            .map(|row| pe_directories::name(row.index))
            .unwrap_or_default();
        let what = format!("{name} directory");
        match review.and_then(|review| self.stage_pe_change(&review, &what, Then::Window)) {
            Ok(true) => {
                if self.cooperative_analysis && self.editor.analysis_preparation_needed(false) {
                    self.analysis_canceled_generation = None;
                    self.analysis_preparation =
                        Some(AnalysisPreparation::Page(AnalysisPage::PeDirectories));
                } else {
                    self.editor.refresh_analysis();
                    dialog.show_page(AnalysisPage::PeDirectories, self.editor.executable());
                    dialog.selected = selected;
                }
            }
            Ok(false) => {}
            Err(error) => self.notice(error.to_string()),
        }
    }

    /// Route a key to the shown PE editor.
    pub(super) fn pe_edit_key(&mut self, dialog: &mut AnalysisDialog, key: KeyEvent) -> Flow {
        let screen = self.viewport_area;
        let what = if matches!(dialog.pe_edit, Some(PeEdit::Dos(_))) {
            "DOS header"
        } else {
            self.editor
                .executable()
                .map_or("PE header", |image| header_name(image.format))
        };
        match dialog.pe_edit.as_mut() {
            None => Flow::Pass,
            Some(PeEdit::SummaryFlags) => {
                dialog.pe_edit = None;
                Flow::Keep
            }
            Some(PeEdit::Header(list) | PeEdit::Dos(list) | PeEdit::Directory(list)) => {
                if list.editor.is_none() && pressed(&LIST_BINDINGS, key) == Some(Action::Help) {
                    dialog.help =
                        Some(Help::new(HelpTopic::PeHeaderEdit).with_bindings(&LIST_BINDINGS));
                    return Flow::Keep;
                }
                if matches!(list.editor, Some(Editor::Bits { .. }))
                    && pressed(&BITS_BINDINGS, key) == Some(Action::Help)
                {
                    dialog.help =
                        Some(Help::new(HelpTopic::BitsEdit).with_bindings(&BITS_BINDINGS));
                    return Flow::Keep;
                }
                match list.key(key, screen) {
                    ListOutcome::Stay => Flow::Keep,
                    ListOutcome::Cancel => {
                        dialog.pe_edit = None;
                        Flow::Keep
                    }
                    ListOutcome::Update if dialog.page == AnalysisPage::PeDirectories => {
                        let review = list.values.review();
                        self.stage_directory(dialog, review);
                        Flow::Keep
                    }
                    ListOutcome::Update => {
                        let review = list.values.review();
                        // Only the header field changes: hiewbie applies no
                        // relocations for the new base.
                        let base = list.changed_image_base().map(|(before, after)| {
                            format!("Header ImageBase {before:X} -> {after:X}")
                        });
                        self.stage_header(dialog, review, base.as_deref().unwrap_or(what))
                    }
                    // Only the PE list has a Checksum row.
                    ListOutcome::Checksum => Flow::Checksum,
                    // Only the DOS list has size rows. HIEW counts the whole
                    // file; an image inside a larger file counts from its start.
                    ListOutcome::Sizes => {
                        let length = self.editor.document().len().saturating_sub(list.base);
                        if let Err(reason) = list.set_dos_sizes(length) {
                            self.notice(reason);
                        }
                        Flow::Keep
                    }
                    ListOutcome::PastEnd => {
                        self.notice("The field lies past the end of the file");
                        Flow::Keep
                    }
                }
            }
            Some(PeEdit::Sections(_)) => self.section_key(dialog, key),
        }
    }

    fn section_key(&mut self, dialog: &mut AnalysisDialog, key: KeyEvent) -> Flow {
        let screen = self.viewport_area;
        let Some(PeEdit::Sections(edit)) = &mut dialog.pe_edit else {
            return Flow::Pass;
        };
        let cancel = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let Some(sub) = edit.sub.take() else {
            let enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
            if (cancel || enter) && edit.is_touched() {
                edit.sub = Some(SectionDialog::Keep { follow: enter });
                return Flow::Keep;
            }
            return Flow::Pass;
        };
        edit.sub = match sub {
            SectionDialog::Flags | SectionDialog::Full => None,
            SectionDialog::Keep { follow } => match key.code {
                KeyCode::Char('y' | 'Y' | 'n' | 'N') => {
                    // HIEW 8.63 follows the selected row of the working copy
                    // after either answer.
                    let target = edit.row(dialog.selected).map(|row| row.offset);
                    if matches!(key.code, KeyCode::Char('y' | 'Y')) {
                        let review = edit.table.review();
                        if !self.stage_section_table(dialog, review) {
                            return Flow::Keep;
                        }
                    } else {
                        dialog.show_page(AnalysisPage::Overview, self.editor.executable());
                    }
                    if follow && self.follow_section_row(target) {
                        // The window is closed, so no page has to come back.
                        self.analysis_preparation = None;
                        if matches!(key.code, KeyCode::Char('y' | 'Y')) {
                            self.notice(staged_message("Section table", Then::View));
                        }
                        return Flow::Close;
                    }
                    return Flow::Keep;
                }
                KeyCode::Esc if follow => None,
                KeyCode::Esc => {
                    dialog.show_page(AnalysisPage::Overview, self.editor.executable());
                    return Flow::Keep;
                }
                _ => Some(SectionDialog::Keep { follow }),
            },
            SectionDialog::Expand => match key.code {
                KeyCode::Char('y' | 'Y') => {
                    match edit.table.expand().and_then(|()| edit.table.add()) {
                        Ok(index) => {
                            dialog.selected = index;
                            edit.touched = true;
                        }
                        Err(error) => self.notice(error.message()),
                    }
                    None
                }
                KeyCode::Char('n' | 'N') | KeyCode::Esc => None,
                _ => Some(SectionDialog::Expand),
            },
            SectionDialog::Record(index, mut list) => {
                if list.editor.is_none() && pressed(&LIST_BINDINGS, key) == Some(Action::Help) {
                    dialog.help =
                        Some(Help::new(HelpTopic::PeHeaderEdit).with_bindings(&LIST_BINDINGS));
                    Some(SectionDialog::Record(index, list))
                } else {
                    match list.key(key, screen) {
                        // Section records hold no checksum or DOS size row.
                        ListOutcome::Stay
                        | ListOutcome::Checksum
                        | ListOutcome::Sizes
                        | ListOutcome::PastEnd => Some(SectionDialog::Record(index, list)),
                        ListOutcome::Cancel => None,
                        ListOutcome::Update => {
                            match edit.table.store_record(index, &list.values) {
                                Ok(()) => edit.touched = true,
                                Err(error) => self.notice(error.message()),
                            }
                            None
                        }
                    }
                }
            }
            SectionDialog::Shift(mut shift) => {
                if shift.invalid {
                    // Any key closes the alert; the next character replaces the text.
                    shift.invalid = false;
                    shift.input.replace_on_next_input();
                    Some(SectionDialog::Shift(shift))
                } else if cancel {
                    None
                } else if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                    match parse_shift(&shift.input.text()) {
                        Some(delta) => {
                            let result = if shift.offset {
                                edit.table.shift_offset(dialog.selected, delta)
                            } else {
                                edit.table.shift_rva(dialog.selected, delta)
                            };
                            match result {
                                Ok(()) => edit.touched = true,
                                Err(error) => self.notice(error.message()),
                            }
                            None
                        }
                        None => {
                            shift.invalid = true;
                            Some(SectionDialog::Shift(shift))
                        }
                    }
                } else {
                    edit_text(&mut shift.input, key, SHIFT_LIMIT, |character| {
                        (!character.is_control()).then_some(character)
                    });
                    Some(SectionDialog::Shift(shift))
                }
            }
        };
        Flow::Keep
    }

    fn stage_header(
        &mut self,
        dialog: &mut AnalysisDialog,
        review: Result<PeReview, Error>,
        what: &str,
    ) -> Flow {
        match review.and_then(|review| self.stage_pe_change(&review, what, Then::View)) {
            Ok(_) => Flow::Close,
            Err(error) => {
                self.notice(error.to_string());
                dialog.pe_edit = None;
                Flow::Keep
            }
        }
    }

    /// Move to the stored bytes of a working-copy row, as Enter does for a
    /// parsed section.
    fn follow_section_row(&mut self, offset: Option<u32>) -> bool {
        let Some(offset) = offset.map(u64::from) else {
            return false;
        };
        if offset >= self.editor.document().len() {
            self.notice("The selected section has no bytes in the file");
            return false;
        }
        let moved = self.analysis_dispatch(
            Command::GotoFileTarget(FileOffset::new(offset)),
            "Moved to the selected section's file bytes",
        );
        if moved && self.editor.mode() == ViewMode::Hex {
            self.top = self.editor.cursor().get();
            self.hex_unaligned = false;
            self.show_hex_message = false;
        }
        moved
    }

    /// Stage the working copy and return to the summary, or report why not.
    fn stage_section_table(
        &mut self,
        dialog: &mut AnalysisDialog,
        review: Result<PeReview, Error>,
    ) -> bool {
        match review.and_then(|review| self.stage_pe_change(&review, "Section table", Then::Window))
        {
            Ok(_) => {
                // HIEW 8.63 returns to the summary after an ObjTbl update.
                dialog.show_page(AnalysisPage::Overview, None);
                if self.cooperative_analysis && self.editor.analysis_preparation_needed(false) {
                    self.analysis_canceled_generation = None;
                    self.analysis_preparation =
                        Some(AnalysisPreparation::Page(AnalysisPage::Overview));
                } else {
                    self.editor.refresh_analysis();
                    self.defer_pe_summary();
                }
                true
            }
            Err(error) => {
                self.notice(error.to_string());
                if let Some(PeEdit::Sections(edit)) = &mut dialog.pe_edit {
                    edit.sub = None;
                }
                false
            }
        }
    }

    /// Stage a reviewed PE change as an edit transaction, as a checksum repair does.
    fn stage_pe_change(
        &mut self,
        review: &PeReview,
        what: &str,
        then: Then,
    ) -> Result<bool, Error> {
        let format: Option<BinaryFormat> = self.editor.executable().map(|image| image.format);
        let was_editing = self.editor.is_editing();
        let changed = self.editor.stage_pe_review(review)?;
        if changed {
            if !was_editing {
                self.edit_format = format;
            }
            self.clear_hex_entry();
            self.entry_column = match self.editor.mode() {
                ViewMode::Text => EntryColumn::Ascii,
                ViewMode::Hex | ViewMode::Code => EntryColumn::Hex,
            };
            self.file_access = FileAccess::Write;
            self.notice(staged_message(what, then));
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifts_and_values_parse_like_hiew() {
        assert_eq!(parse_shift("-3000"), Some(-0x3000));
        assert_eq!(parse_shift("+1000"), Some(0x1000));
        assert_eq!(parse_shift("200"), Some(0x200));
        assert_eq!(parse_shift("12345678G9ABCDE"), None);
        assert_eq!(parse_shift(""), None);
        assert_eq!(parse_shift("-"), None);
        assert_eq!(parse_hex("123456789AB", false), 0xffff_ffff);
        assert_eq!(parse_hex("1FF", false), 0x1ff);
        assert_eq!(parse_hex("FFFFFFFFFFF", true), 0xfff_ffff_ffff);
        assert_eq!(parse_hex("", false), 0);
    }

    #[test]
    fn flag_rows_list_set_bits_from_the_top() {
        let (left, right) = header_flag_rows(0x0103, 0x8140, 0);
        assert_eq!(
            left,
            [
                "0103 =Characteristics",
                "0100:32 bit machine",
                "0002:Executable",
                "0001:Relocations stripped"
            ]
        );
        assert_eq!(
            right,
            [
                "8140 =DLL flag",
                "8000:Terminal Server aware",
                "0100:NX compatible",
                "0040:Dynamic base",
                "",
                "00000000 =Loader flag"
            ]
        );
        let (left, right) = section_flag_rows(0x6000_0020);
        assert_eq!(left, ["40000000:Readable", "20000000:Executable"]);
        assert_eq!(right, ["00000020:Code"]);
        let (left, right) = section_flag_rows(u32::MAX);
        assert_eq!((left.len(), right.len()), (13, 16));
        assert_eq!(right[2], "00002000:");
    }

    #[test]
    fn editors_avoid_the_selected_row() {
        let screen = Rect::new(0, 0, 80, 25);
        assert_eq!(editor_y(screen, 4), 10);
        assert_eq!(editor_y(screen, 10), 11);
        assert_eq!(editor_y(screen, 12), 13);
        assert_eq!(editor_y(screen, 13), 7);
        assert_eq!(editor_y(screen, 15), 9);
        assert_eq!(editor_y(screen, 17), 10);
        assert_eq!(editor_y(Rect::new(0, 0, 100, 35), 4), 15);
    }
}
