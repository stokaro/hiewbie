use std::time::Instant;

use hiewbie_core::formats::{BinaryFormat, Endian};
use hiewbie_core::{
    ByteSource, CodeNameSource, Command, CursorOffsetMenu, CursorOffsetTarget, Editor, FileOffset,
    IntegerTarget, IntegerWidth, PointerName, PointerNameSource, ViewMode,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::modal_keys::{self, HELP_KEYS};
use super::mouse::{ListGesture, ListPointer};
use super::{Dialog, Help, HelpTopic, Ui, UiAction, escaped_text, is_control_char, render};

/// The frame of HIEW 8.63, which has no names.
const TABLE_WIDTH: u16 = 45;
/// The longest kind of a name.
const KIND_WIDTH: usize = 6;

pub(super) struct OffsetDialog {
    menu: CursorOffsetMenu,
    origin: FileOffset,
    pointer_width: IntegerWidth,
    mode: ViewMode,
    selected: u64,
    first: u64,
    visible: u64,
    rows: u64,
    /// The table has a column for the names of the targets.
    names: bool,
    pub(super) help: Option<Help>,
    pub(super) pointer: ListPointer,
}

const RELATIVE_CHOICES: [(IntegerWidth, Endian); 5] = [
    (IntegerWidth::Byte, Endian::Little),
    (IntegerWidth::Word, Endian::Little),
    (IntegerWidth::Word, Endian::Big),
    (IntegerWidth::Dword, Endian::Little),
    (IntegerWidth::Dword, Endian::Big),
];

impl OffsetDialog {
    pub(super) fn new<S: ByteSource>(editor: &mut Editor<S>, menu: CursorOffsetMenu) -> Self {
        let origin = editor.cursor();
        let pointer_width = editor.cursor_offset_width();
        let stride = pointer_width.bytes() as u64;
        let rows = match menu {
            CursorOffsetMenu::Table => {
                editor
                    .document()
                    .len()
                    .saturating_sub(origin.get() % stride)
                    / stride
            }
            CursorOffsetMenu::Absolute => {
                if pointer_width == IntegerWidth::Qword {
                    6
                } else {
                    4
                }
            }
            CursorOffsetMenu::Relative => RELATIVE_CHOICES.len() as u64,
        };
        let selected = if menu == CursorOffsetMenu::Table {
            (origin.get() / stride).min(rows.saturating_sub(1))
        } else {
            0
        };
        Self {
            menu,
            origin,
            pointer_width,
            mode: editor.mode(),
            selected,
            first: selected,
            visible: 1,
            rows,
            names: menu == CursorOffsetMenu::Table && has_names(editor),
            help: None,
            pointer: ListPointer::default(),
        }
    }

    fn choice(&self, index: u64) -> (FileOffset, CursorOffsetTarget) {
        match self.menu {
            CursorOffsetMenu::Table => {
                let stride = self.pointer_width.bytes() as u64;
                let at = self.origin.get() % stride + index * stride;
                (
                    FileOffset::new(at),
                    CursorOffsetTarget::Absolute {
                        width: self.pointer_width,
                        mode: self.mode,
                    },
                )
            }
            CursorOffsetMenu::Absolute => {
                let width = [IntegerWidth::Word, IntegerWidth::Dword, IntegerWidth::Qword]
                    [index as usize / 2];
                let mode = if index.is_multiple_of(2) {
                    ViewMode::Hex
                } else {
                    ViewMode::Code
                };
                (self.origin, CursorOffsetTarget::Absolute { width, mode })
            }
            CursorOffsetMenu::Relative => {
                let (width, order) = RELATIVE_CHOICES[index as usize];
                (self.origin, CursorOffsetTarget::Relative { width, order })
            }
        }
    }

    fn keep_selection_visible(&mut self) {
        let visible = self.visible.max(1);
        self.first = self
            .first
            .clamp((self.selected + 1).saturating_sub(visible), self.selected)
            .min(self.rows.saturating_sub(visible));
    }

    /// The names of the targets in the visible rows.
    fn names<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        height: u16,
    ) -> Vec<Option<PointerName>> {
        if !self.names {
            return Vec::new();
        }
        let pointers: Vec<(FileOffset, u64)> = (self.first..self.rows)
            .take(height.into())
            .map(|index| {
                let (offset, _) = self.choice(index);
                let target = IntegerTarget {
                    offset,
                    width: self.pointer_width,
                    order: Endian::Little,
                };
                (
                    offset,
                    editor.read_cursor_offset(target).unwrap_or_default(),
                )
            })
            .collect();
        editor.pointer_names(&pointers)
    }

    pub(super) fn render<S: ByteSource>(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        editor: &mut Editor<S>,
    ) {
        let (width, height, title) = match self.menu {
            CursorOffsetMenu::Table => {
                let width = if self.names {
                    area.width.saturating_sub(4).max(TABLE_WIDTH)
                } else {
                    TABLE_WIDTH
                };
                (width, area.height.saturating_sub(4).min(260), "")
            }
            CursorOffsetMenu::Absolute => (33, self.rows as u16 + 4, " Go to "),
            CursorOffsetMenu::Relative => (18, self.rows as u16 + 4, ""),
        };
        let surface =
            render::centered_offset_menu(frame, area, width, height, Line::raw(title).centered());
        let body = surface.content.inner(Margin::new(1, 0));
        self.visible = u64::from(body.height);
        let previous_first = self.first;
        self.keep_selection_visible();
        if self.first != previous_first {
            self.pointer.reset();
        }
        let visible_rows = self.rows.saturating_sub(self.first).min(self.visible);
        self.pointer
            .frame(body, 0, visible_rows as usize, surface.close);
        if self.rows == 0 && body.height > 0 {
            frame.render_widget(
                Paragraph::new("No complete pointer").style(render::HEADER),
                render::row(body, 0),
            );
        }

        let names = self.names(editor, body.height);
        for (slot, index) in (self.first..self.rows).take(body.height.into()).enumerate() {
            let (offset, target) = self.choice(index);
            let (width, order) = match target {
                CursorOffsetTarget::Absolute { width, .. } => (width, Endian::Little),
                CursorOffsetTarget::Relative { width, order } => (width, order),
            };
            let value = match editor.read_cursor_offset(IntegerTarget {
                offset,
                width,
                order,
            }) {
                Ok(value) => format_address(value, width == IntegerWidth::Qword, width.bytes() * 2),
                Err(_) => "—".into(),
            };
            let label = match self.menu {
                CursorOffsetMenu::Table => {
                    let (address, mapped) = editor.view_address(offset);
                    let (address, mapped) = editor
                        .unit_address(address, mapped)
                        .map_or((address, mapped), |address| (address, true));
                    let source = format_address(
                        address,
                        width == IntegerWidth::Qword || address > u64::from(u32::MAX),
                        8,
                    );
                    let mark = if mapped { '.' } else { ' ' };
                    let row = format!("{mark}{source}: {value}");
                    match names.get(slot) {
                        Some(Some(name)) => named_row(&row, name, body.width.into()),
                        _ => row,
                    }
                }
                CursorOffsetMenu::Absolute => {
                    let mode = if matches!(
                        target,
                        CursorOffsetTarget::Absolute {
                            mode: ViewMode::Hex,
                            ..
                        }
                    ) {
                        "Hex"
                    } else {
                        "Code"
                    };
                    format!("{value:>17} │ {mode:<5}")
                }
                CursorOffsetMenu::Relative => format!("{value:>9} "),
            };
            let style = if index == self.selected {
                Style::new().fg(Color::White).bg(Color::Black)
            } else {
                render::HEADER.fg(Color::Blue)
            };
            frame.render_widget(
                Paragraph::new(label).style(style),
                render::row(body, slot as u16),
            );
        }
    }
}

/// Whether a pointer in this file can have a name.
fn has_names<S: ByteSource>(editor: &Editor<S>) -> bool {
    let image = editor.executable().is_some_and(|image| {
        matches!(
            image.format,
            BinaryFormat::Pe32 | BinaryFormat::Pe64 | BinaryFormat::MachO32 | BinaryFormat::MachO64
        )
    });
    let named = |entry: &hiewbie_core::annotations::Annotation| {
        matches!(
            entry.value,
            hiewbie_core::annotations::AnnotationValue::Name(_)
        )
    };
    image || editor.annotations().entries().iter().any(named)
}

/// The pointer, the name of its target and, at the right edge, where the name
/// comes from.
fn named_row(row: &str, name: &PointerName, width: usize) -> String {
    let stored = escaped_text(&name.text);
    let (text, kind) = match &name.source {
        PointerNameSource::Name(CodeNameSource::User) => (stored, "name"),
        PointerNameSource::Name(CodeNameSource::Extension(id)) => {
            (format!("[{}] {stored}", escaped_text(id)), "name")
        }
        PointerNameSource::Name(CodeNameSource::Export { .. }) => (stored, "export"),
        PointerNameSource::Name(CodeNameSource::Symbol) => (stored, "symbol"),
        PointerNameSource::Name(CodeNameSource::ImportedSymbol) => (stored, "slot"),
        PointerNameSource::Import => (stored, "import"),
        PointerNameSource::ImportSlot => (stored, "slot"),
        PointerNameSource::ResourceString { id } => (format!("#{id} \"{stored}\""), "string"),
        PointerNameSource::Text { wide: false } => (format!("\"{stored}\""), "text"),
        PointerNameSource::Text { wide: true } => (format!("L\"{stored}\""), "text"),
    };
    let room = width.saturating_sub(row.chars().count() + KIND_WIDTH + 3);
    let text = fitted(&text, room);
    format!("{row}  {text} {kind:>KIND_WIDTH$}")
}

/// Cut or fill a text to a number of cells. A wide character takes two.
pub(super) fn fitted(text: &str, cells: usize) -> String {
    column(text, cells, "→")
}

/// Cut or fill a text to a number of cells. A cut text ends in `mark`, which is
/// empty or takes one cell.
pub(super) fn column(text: &str, cells: usize, mark: &str) -> String {
    let mut shown = String::new();
    let mut used = 0;
    for character in text.chars() {
        shown.push(character);
        used = Span::raw(&shown).width();
        if used > cells {
            let mark = if cells == 0 { "" } else { mark };
            let room = cells - Span::raw(mark).width();
            while used > room && shown.pop().is_some() {
                used = Span::raw(&shown).width();
            }
            shown.push_str(mark);
            used += Span::raw(mark).width();
            break;
        }
    }
    shown + &" ".repeat(cells.saturating_sub(used))
}

fn format_address(value: u64, split: bool, digits: usize) -> String {
    if split {
        format!("{:08X}`{:08X}", value >> 32, value as u32)
    } else {
        format!("{value:0digits$X}")
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn cursor_offset_mouse(
        &mut self,
        event: MouseEvent,
        now: Instant,
    ) -> Option<UiAction> {
        let Some(Dialog::CursorOffsets(dialog)) = &mut self.dialog else {
            return None;
        };
        let code = match dialog.pointer.gesture(event, now)? {
            ListGesture::Select(row) => {
                dialog.selected = dialog.first + row as u64;
                return Some(UiAction::Continue);
            }
            ListGesture::Activate(row) if dialog.menu != CursorOffsetMenu::Table => {
                dialog.selected = dialog.first + row as u64;
                KeyCode::Enter
            }
            ListGesture::Activate(_) => return Some(UiAction::Continue),
            ListGesture::Close => KeyCode::Esc,
            ListGesture::Scroll(_) => return None,
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    pub(super) fn cursor_offset_key(
        &mut self,
        mut dialog: OffsetDialog,
        key: KeyEvent,
    ) -> UiAction {
        dialog.pointer.reset();
        let Some(key) = Help::route_key(&mut dialog.help, key) else {
            self.dialog = Some(Dialog::CursorOffsets(dialog));
            return UiAction::Continue;
        };
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.hint("Dialog canceled");
            return UiAction::Continue;
        }
        if modal_keys::action(HELP_KEYS, key).is_some() {
            let topic = if dialog.menu == CursorOffsetMenu::Table {
                HelpTopic::OffsetTable
            } else {
                HelpTopic::OffsetChoices
            };
            dialog.help = Some(Help::new(topic));
        } else if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Up => dialog.selected = dialog.selected.saturating_sub(1),
                KeyCode::Down => {
                    dialog.selected = (dialog.selected + 1).min(dialog.rows.saturating_sub(1))
                }
                KeyCode::PageUp => {
                    dialog.selected = dialog.selected.saturating_sub(dialog.visible.max(1))
                }
                KeyCode::PageDown => {
                    dialog.selected = dialog
                        .selected
                        .saturating_add(dialog.visible.max(1))
                        .min(dialog.rows.saturating_sub(1))
                }
                KeyCode::Home => dialog.selected = 0,
                KeyCode::End => dialog.selected = dialog.rows.saturating_sub(1),
                KeyCode::Backspace
                    if dialog.menu == CursorOffsetMenu::Table && dialog.rows != 0 =>
                {
                    let (source, _) = dialog.choice(dialog.selected);
                    return self.dispatch(Command::GotoFileTarget(source));
                }
                KeyCode::Enter if dialog.rows != 0 => {
                    let (source, target) = dialog.choice(dialog.selected);
                    return self.dispatch(Command::FollowCursorOffset { source, target });
                }
                _ => {}
            }
        }
        self.dialog = Some(Dialog::CursorOffsets(dialog));
        UiAction::Continue
    }
}
