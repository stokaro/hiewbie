use hiewbie_core::encoding::{EncodingId, IsoPatchDraft, IsoPatchPreview, IsoPatchProgress};
use hiewbie_core::strings::StringEncoding;
use hiewbie_core::{ByteSource, Command, ViewMode};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::Field;
use super::render::{FOCUSED_ROW, PANEL, dialog_surface_layout, render_edit_field, row};
use super::{Dialog, RECOVERY_EDIT_NOTICE, Ui, UiAction, escaped_text, unsafe_terminal_character};

const LABELS: [&str; 3] = [
    "Source offset (hex)",
    "Source length (hex)",
    "Replacement text",
];
const TEXT_LIMIT: usize = 4096;

enum Phase {
    Entry,
    Preparing {
        draft: Box<IsoPatchDraft>,
        status: String,
    },
    Review(IsoPatchPreview),
}

pub(super) struct Panel {
    encoding: EncodingId,
    phase: Phase,
    fields: [Field<char>; 3],
    focused: usize,
    error: Option<String>,
    first_line: usize,
    visible_lines: usize,
}

impl Panel {
    pub(super) fn paste_limit(&self) -> Option<usize> {
        matches!(self.phase, Phase::Entry).then(|| self.field_limit())
    }

    fn field_limit(&self) -> usize {
        if self.focused == 2 { TEXT_LIMIT } else { 18 }
    }

    fn update_field(&mut self, data: &str) -> Result<(), &'static str> {
        let limit = self.field_limit();
        if data.len() > limit {
            return Err("Input exceeds the field limit");
        }
        if self.focused == 2 {
            if data
                .chars()
                .any(|ch| !matches!(ch, '\n' | '\t') && unsafe_terminal_character(ch))
            {
                return Err("Replacement contains control characters");
            }
        } else if !data
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || matches!(byte, b'x' | b'X'))
        {
            return Err("Enter hexadecimal digits");
        }
        self.fields[self.focused].put_text(data, limit)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some(limit) = self.paste_limit() {
            self.error = data
                .and_then(|text| {
                    if text.len() > limit {
                        return Err("Paste exceeds the field limit");
                    }
                    self.update_field(&text.replace("\r\n", "\n"))
                })
                .err()
                .map(str::to_owned);
        }
    }

    pub(super) fn render(&mut self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        let height = if matches!(self.phase, Phase::Review(_)) {
            19
        } else {
            12
        };
        let surface =
            dialog_surface_layout(frame, area, 70, height, " Edit ISO-2022-JP text ", PANEL);
        let body = surface.content;
        if body.height < 2 || body.width == 0 {
            return surface.close;
        }
        let note = match &self.phase {
            Phase::Entry => {
                for (index, (label, field)) in LABELS.iter().zip(&self.fields).enumerate() {
                    let active = index == self.focused;
                    if body.height < 7 && !active {
                        continue;
                    }
                    let y = if body.height < 7 { 0 } else { index as u16 * 2 };
                    frame.render_widget(Paragraph::new(*label).style(PANEL), row(body, y));
                    render_edit_field(
                        frame,
                        row(body, y + 1),
                        &field.text(),
                        active.then(|| field.caret()),
                        if active { FOCUSED_ROW } else { PANEL },
                        active,
                    );
                }
                "Tab changes field  Enter previews  Esc cancels"
            }
            Phase::Preparing { status, .. } => {
                frame.render_widget(Paragraph::new(status.as_str()).style(PANEL), row(body, 0));
                "Esc cancels"
            }
            Phase::Review(preview) => {
                let summary = format!(
                    "Source 0x{:X} + 0x{:X}   Delta {:+} bytes",
                    preview.range().offset.get(),
                    preview.range().len,
                    preview.length_change()
                );
                frame.render_widget(Paragraph::new(summary).style(PANEL), row(body, 0));
                let columns = (usize::from(body.width).saturating_sub(8) / 3).clamp(1, 16);
                let byte_rows = preview.bytes().len().div_ceil(columns).max(1);
                let line_count = 2 + byte_rows + preview.transitions().len().max(1);
                self.visible_lines = usize::from(body.height).saturating_sub(2);
                self.first_line = self
                    .first_line
                    .min(line_count.saturating_sub(self.visible_lines.max(1)));
                let transition_rows = preview.transitions().iter().map(|transition| {
                    format!(
                        "+{:04X}  {}",
                        transition.replacement_offset,
                        hex(&transition.designation)
                    )
                });
                let byte_lines = preview
                    .bytes()
                    .chunks(columns)
                    .enumerate()
                    .map(|(index, bytes)| format!("+{:04X}  {}", index * columns, hex(bytes)));
                let lines = std::iter::once("Replacement bytes".to_owned())
                    .chain(preview.bytes().is_empty().then(|| "(empty)".to_owned()))
                    .chain(byte_lines)
                    .chain(std::iter::once("State transitions".to_owned()))
                    .chain(
                        preview
                            .transitions()
                            .is_empty()
                            .then(|| "(none)".to_owned()),
                    )
                    .chain(transition_rows)
                    .skip(self.first_line)
                    .take(self.visible_lines)
                    .map(Line::from)
                    .collect::<Vec<_>>();
                if self.visible_lines != 0 {
                    frame.render_widget(
                        Paragraph::new(lines).style(PANEL),
                        Rect::new(body.x, body.y + 1, body.width, body.height - 2),
                    );
                }
                "Enter applies  PgUp/PgDn scroll  Backspace edits  Esc cancels"
            }
        };
        if body.height > 2 || !matches!(self.phase, Phase::Entry) {
            frame.render_widget(
                Paragraph::new(
                    self.error
                        .as_deref()
                        .map_or_else(|| note.to_owned(), escaped_text),
                )
                .style(PANEL),
                row(body, body.height - 1),
            );
        }
        surface.close
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::new();
    for (index, byte) in bytes.iter().enumerate() {
        if index != 0 {
            output.push(' ');
        }
        let _ = write!(output, "{byte:02X}");
    }
    output
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn begin_edit_or_text_patch(&mut self) -> UiAction {
        if self.editor.mode() != ViewMode::Text {
            return self.begin_edit();
        }
        let encoding = match self.current_text_profile() {
            StringEncoding::Native(id) if IsoPatchDraft::supports_encoding(id) => id,
            _ => return self.begin_edit(),
        };
        if self.recovery_on_open {
            self.notice(RECOVERY_EDIT_NOTICE);
            return UiAction::Continue;
        }
        if self.editor.is_read_only() {
            self.notice("The document is open read-only");
            return UiAction::Continue;
        }
        if self.pending_nibble.is_some() {
            self.notice("Finish the current Hex byte before preparing a Text patch");
            return UiAction::Continue;
        }
        let block = self
            .editor
            .block_selection()
            .filter(|block| !block.is_marking);
        let (offset, length) = block.map_or_else(
            || (self.editor.cursor().get(), 0),
            |block| (block.range.offset.get(), block.range.len),
        );
        let field = |value| {
            let mut field = Field::inserting(format!("{value:X}").chars().collect());
            field.replace_on_next_input();
            field
        };
        self.dialog = Some(Dialog::TextPatch(Box::new(Panel {
            encoding,
            phase: Phase::Entry,
            fields: [field(offset), field(length), Field::inserting(Vec::new())],
            focused: 0,
            error: None,
            first_line: 0,
            visible_lines: 1,
        })));
        UiAction::Continue
    }

    pub(super) fn text_patch_pending(&self) -> bool {
        matches!(&self.dialog, Some(Dialog::TextPatch(panel)) if matches!(panel.phase, Phase::Preparing { .. }))
    }

    pub(super) fn step_text_patch(&mut self) {
        let Some(Dialog::TextPatch(panel)) = &mut self.dialog else {
            return;
        };
        let Phase::Preparing { draft, status } = &mut panel.phase else {
            return;
        };
        match draft.step(self.editor.document_mut(), 16 * 1024) {
            Ok(IsoPatchProgress::Indexing(position)) => {
                *status = format!(
                    "Indexing decoder context {:X} / {:X}",
                    position.indexed_until, position.target
                );
            }
            Ok(IsoPatchProgress::Reading { read, total }) => {
                *status = format!("Reading source context {read} / {total} bytes");
            }
            Ok(IsoPatchProgress::Ready(preview)) => {
                panel.first_line = 0;
                panel.phase = Phase::Review(preview);
            }
            Err(error) => {
                panel.phase = Phase::Entry;
                panel.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn text_patch_key(&mut self, mut panel: Box<Panel>, key: KeyEvent) -> UiAction {
        if key.code == KeyCode::Esc {
            return UiAction::Continue;
        }
        panel.error = None;
        match &panel.phase {
            Phase::Entry => match (key.code, key.modifiers) {
                (KeyCode::Tab, KeyModifiers::NONE) => panel.focused = (panel.focused + 1) % 3,
                (KeyCode::BackTab, _) => panel.focused = (panel.focused + 2) % 3,
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    let [offset, length, text] = &panel.fields;
                    let draft = IsoPatchDraft::parse_range(&offset.text(), &length.text())
                        .and_then(|range| {
                            IsoPatchDraft::begin(
                                self.editor.document(),
                                panel.encoding,
                                range,
                                text.text(),
                            )
                        });
                    match draft {
                        Ok(draft) => {
                            panel.phase = Phase::Preparing {
                                draft: Box::new(draft),
                                status: "Checking decoder context".into(),
                            }
                        }
                        Err(error) => panel.error = Some(error.to_string()),
                    }
                }
                (KeyCode::Enter, KeyModifiers::SHIFT) if panel.focused == 2 => {
                    panel.error = panel.update_field("\n").err().map(str::to_owned);
                }
                _ if panel.fields[panel.focused].edits(key) => {}
                (KeyCode::Char(ch), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                    panel.error = panel
                        .update_field(ch.encode_utf8(&mut [0; 4]))
                        .err()
                        .map(str::to_owned);
                }
                _ => {}
            },
            Phase::Preparing { .. } => {}
            Phase::Review(preview) if key.modifiers.is_empty() => match key.code {
                KeyCode::Enter if key.kind == KeyEventKind::Press => {
                    let opened = !self.editor.is_editing();
                    if opened {
                        self.begin_edit();
                    }
                    if self.editor.is_editing() {
                        let old_length = self.editor.document().len();
                        let result = self.editor.stage_iso_text_patch(preview);
                        if opened && !matches!(result, Ok(true)) {
                            self.dispatch(Command::DiscardEdit);
                        }
                        match result {
                            Ok(true) => {
                                self.mode_viewports = Default::default();
                                self.text.end_search_anchor = None;
                                if self.editor.document().len() != old_length {
                                    self.reset_structural_view();
                                }
                                self.hint("Text patch staged. F9 saves and Esc discards");
                            }
                            Ok(false) => {
                                self.notice("The reviewed bytes already match the document")
                            }
                            Err(error) => self.notice(error.to_string()),
                        }
                    }
                    return UiAction::Continue;
                }
                KeyCode::Backspace => panel.phase = Phase::Entry,
                KeyCode::Home => panel.first_line = 0,
                KeyCode::End => panel.first_line = usize::MAX,
                KeyCode::Up => panel.first_line = panel.first_line.saturating_sub(1),
                KeyCode::Down => panel.first_line = panel.first_line.saturating_add(1),
                KeyCode::PageUp => {
                    panel.first_line = panel.first_line.saturating_sub(panel.visible_lines)
                }
                KeyCode::PageDown => {
                    panel.first_line = panel.first_line.saturating_add(panel.visible_lines)
                }
                _ => {}
            },
            Phase::Review(_) => {}
        }
        self.dialog = Some(Dialog::TextPatch(panel));
        UiAction::Continue
    }
}
