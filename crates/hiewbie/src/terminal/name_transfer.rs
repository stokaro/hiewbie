use std::path::PathBuf;

use hiewbie_core::{
    ByteSource,
    annotations::{
        AnnotationDomain,
        name_transfer::{ImportChoice, NamePreview},
    },
};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    Dialog, Ui, UiAction, annotations, escaped_text,
    field::TextField,
    is_control_char,
    render::{PANEL, dialog_surface, render_edit_field, row},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Direction {
    Import,
    Export,
}

pub(super) struct Panel {
    direction: Direction,
    path: TextField,
    preview: Option<Box<NamePreview>>,
    first: usize,
    error: String,
}

impl Panel {
    pub(super) fn new(direction: Direction) -> Self {
        Self {
            direction,
            path: TextField::path(),
            preview: None,
            first: 0,
            error: String::new(),
        }
    }

    pub(super) fn has_caret(&self) -> bool {
        self.preview.is_none()
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret() {
            self.error = self.path.paste(data).err().unwrap_or_default().into();
        }
    }

    pub(super) fn apply_preview(&self) -> Option<&NamePreview> {
        self.preview.as_deref()
    }

    pub(super) fn reviewed(&mut self, preview: NamePreview) {
        self.preview = Some(Box::new(preview));
        self.error.clear();
    }

    pub(super) fn error(&mut self, error: impl ToString) {
        self.error = error.to_string();
    }

    fn key(&mut self, key: KeyEvent) -> Option<UiAction> {
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return None;
        }
        let plain = key.modifiers == KeyModifiers::NONE;
        if let Some(preview) = &mut self.preview {
            let count = preview.rows().len();
            let last = (count + preview.skipped_map_names().len()).saturating_sub(1);
            if plain {
                match key.code {
                    KeyCode::F(2) => return Some(UiAction::ApplyNames(ImportChoice::Merge)),
                    KeyCode::F(3) => return Some(UiAction::ApplyNames(ImportChoice::Replace)),
                    KeyCode::PageUp => self.first = self.first.saturating_sub(8),
                    KeyCode::PageDown => self.first = (self.first + 8).min(last),
                    KeyCode::Up => self.first = self.first.saturating_sub(1),
                    KeyCode::Down => self.first = (self.first + 1).min(last),
                    KeyCode::Char(' ') => {
                        if let Some(index) = self.first.checked_sub(count) {
                            preview.toggle_map_alias(index);
                        }
                    }
                    _ => {}
                }
            }
        } else if key.code == KeyCode::Enter && plain {
            if self.path.is_empty() {
                self.error("Enter a Names file path");
            } else {
                return Some(UiAction::NamesFile(
                    self.direction,
                    PathBuf::from(self.path.text()),
                ));
            }
        } else {
            match self.path.edit(key) {
                Ok(true) => self.error.clear(),
                Ok(false) => {}
                Err(error) => self.error = error.into(),
            }
        }
        Some(UiAction::Continue)
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let title = match self.direction {
            Direction::Import => " Import HIEW names ",
            Direction::Export => " Export HIEW names ",
        };
        let body = dialog_surface(frame, area, 76, 15, title, PANEL);
        let mut lines = Vec::new();
        if let Some(preview) = &self.preview {
            lines.push(Line::raw(format!(
                "{} records · {} existing names or comments",
                preview.rows().len(),
                preview.replaced_text_count(),
            )));
            lines.push(Line::raw(
                "F2 Merge · F3 Replace all names and comments · Esc Cancel",
            ));
            if preview.omitted_map_rows != 0 {
                lines.push(Line::raw(format!(
                    "Linker headers and unsupported rows omitted: {}",
                    preview.omitted_map_rows,
                )));
            }
            let skipped = preview.skipped_map_names();
            if skipped.iter().any(|name| name.alias_address.is_some()) {
                lines.push(Line::raw(format!(
                    "{} flagged symbols · {} aliases chosen · Space picks first row",
                    skipped.len(),
                    preview.selected_alias_count(),
                )));
            } else if !skipped.is_empty() {
                lines.push(Line::raw(format!(
                    "{} public symbols skipped. Scroll for details.",
                    skipped.len()
                )));
            }
            let rows = preview.rows().map(|(anchor, value)| {
                let domain = match anchor.domain {
                    AnnotationDomain::File => "FO",
                    AnnotationDomain::Virtual => "VA",
                    AnnotationDomain::Slice => "SL",
                };
                let marker = if matches!(
                    value,
                    hiewbie_core::annotations::AnnotationValue::Comment(_)
                ) {
                    "*"
                } else {
                    ""
                };
                Line::raw(format!(
                    "{domain} {:016X} · file {:X} · {marker}{}",
                    anchor.address,
                    anchor.offset,
                    escaped_text(value.text().unwrap_or_default()),
                ))
            });
            let skipped_rows =
                skipped
                    .iter()
                    .enumerate()
                    .map(|(index, row)| match row.alias_address {
                        Some(address) => {
                            let mark = if preview.alias_is_selected(index) {
                                "[x]"
                            } else {
                                "[ ]"
                            };
                            let kind = if row.is_comment() {
                                "Reference"
                            } else {
                                "Alias"
                            };
                            Line::raw(format!(
                                "{mark} {kind} {:08X} · {}",
                                address,
                                escaped_text(&row.name)
                            ))
                        }
                        None => Line::raw(format!(
                            "Skipped line {}: {} · {}",
                            row.line,
                            row.reason,
                            escaped_text(&row.name)
                        )),
                    });
            lines.extend(
                rows.chain(skipped_rows)
                    .skip(self.first)
                    .take(8)
                    .enumerate()
                    .map(|(row, mut line)| {
                        if !skipped.is_empty() {
                            line.spans
                                .insert(0, Span::raw(if row == 0 { "> " } else { "  " }));
                        }
                        line
                    }),
            );
        } else {
            match self.direction {
                Direction::Import => lines.extend([
                    Line::raw(".names, .namet, .map, .lldmap · Enter Review · Esc Cancel"),
                    Line::default(),
                ]),
                Direction::Export => lines.extend([
                    Line::raw(".names .namet .map .gnu.map .borland.map .dede.map .lldmap"),
                    Line::raw("Enter Write · Esc Cancel"),
                ]),
            }
        }
        if !self.error.is_empty() {
            lines.push(Line::raw(escaped_text(&self.error)));
        }
        frame.render_widget(Paragraph::new(lines).style(PANEL), body);
        if self.has_caret() && body.height > 1 {
            render_edit_field(
                frame,
                row(body, 1),
                &self.path.text(),
                self.path.active_caret(),
                PANEL,
                true,
            );
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn name_transfer_key(&mut self, mut panel: Panel, key: KeyEvent) -> UiAction {
        if let Some(action) = panel.key(key) {
            self.dialog = Some(Dialog::NameTransfer(Box::new(panel)));
            action
        } else {
            self.dialog = Some(Dialog::Annotations(annotations::Panel::list(0, "")));
            UiAction::Continue
        }
    }
}
