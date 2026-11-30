use std::{path::Path, time::Instant};

use hiewbie::file::FileSource;
use hiewbie_core::extensions::{Catalog, MAX_MANIFEST_BYTES, Operation};
use hiewbie_core::{ByteSource, Command, Document, FileOffset};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent},
    layout::{Margin, Rect},
    text::Line,
    widgets::Paragraph,
};

use super::field::{History, TextField};
use super::modal_keys::{self, Binding};
use super::mouse::{ListGesture, ListPointer};
use super::render::{FOCUSED_ROW, PANEL, dialog_surface_layout, row};
use super::{Dialog, Help, HelpTopic, Ui, UiAction, escaped_text, is_control_char};

#[derive(Clone, Copy)]
pub(super) enum ExtensionAction {
    Help,
    Load,
}

const MANIFEST_KEYS: &[Binding<ExtensionAction>] =
    &[Binding::new(1, "Help", ExtensionAction::Help)];
const LIST_KEYS: &[Binding<ExtensionAction>] = &[
    Binding::new(1, "Help", ExtensionAction::Help),
    Binding::new(2, "Load", ExtensionAction::Load).documented("Load a local .hxe manifest"),
];

#[derive(Default)]
pub(super) struct ExtensionPicker {
    pub(super) help: Option<Help>,
    selected: usize,
    path: Option<TextField>,
    error: Option<String>,
    pointer: ListPointer,
}

impl ExtensionPicker {
    pub(super) fn clear_pointer(&mut self) {
        self.pointer = ListPointer::default();
    }

    pub(super) fn functions(&self) -> &'static [Binding<ExtensionAction>] {
        if self.help.is_some() {
            &[]
        } else if let Some(path) = &self.path {
            if path.browsing_history() {
                &[]
            } else {
                MANIFEST_KEYS
            }
        } else {
            LIST_KEYS
        }
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.path
            .as_ref()
            .filter(|path| self.help.is_none() && !path.browsing_history())
            .map(TextField::limit)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some(path) = &mut self.path
            && self.help.is_none()
            && !path.browsing_history()
        {
            self.error = path.paste(data).err().map(str::to_owned);
        }
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        catalog: &Catalog,
        history: &History<String>,
    ) {
        let surface = dialog_surface_layout(
            frame,
            area,
            66,
            (catalog.len() as u16 + 7).min(17),
            Line::from(" Extensions ").centered(),
            PANEL,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        if let Some(path) = &self.path {
            self.pointer.frame(Rect::default(), 0, 0, surface.close);
            let field = row(body, 0);
            frame.render_widget(Paragraph::new("Path: ").style(FOCUSED_ROW), field);
            if field.width > 6 {
                path.render(
                    frame,
                    Rect::new(field.x + 6, field.y, field.width - 6, 1),
                    true,
                    false,
                );
            }
            frame.render_widget(
                Paragraph::new(
                    self.error
                        .as_deref()
                        .unwrap_or("Enter loads a local .hxe manifest"),
                )
                .style(PANEL),
                row(body, 1),
            );
            path.render_history(frame, area, history);
            return;
        }

        let height = usize::from(body.height.saturating_sub(3));
        let first = self.selected.saturating_sub(height.saturating_sub(1));
        self.pointer.frame(
            Rect {
                height: height as u16,
                ..body
            },
            first,
            catalog.len(),
            surface.close,
        );
        for index in first..catalog.len().min(first + height) {
            if let Some((name, _)) = catalog.entry(index) {
                let style = if index == self.selected {
                    FOCUSED_ROW
                } else {
                    PANEL
                };
                frame.render_widget(
                    Paragraph::new(name).style(style),
                    row(body, (index - first) as u16),
                );
            }
        }
        let detail = self.error.as_deref().or_else(|| {
            catalog
                .entry(self.selected)
                .map(|(_, operation)| operation.description())
        });
        let footer = [
            detail.unwrap_or(""),
            "Original Windows HEM loader unavailable",
            "Enter runs | F2 loads manifest | F1 Help | Esc closes",
        ];
        for (index, label) in footer.into_iter().enumerate() {
            frame.render_widget(
                Paragraph::new(label).style(PANEL),
                row(body, (height + index) as u16),
            );
        }
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn extension_key(&mut self, mut picker: ExtensionPicker, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut picker.help, key) else {
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        };
        if let Some(path) = &mut picker.path
            && path.history_key(key, &self.extension_path_history)
        {
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        }
        if let Some(Ok(action)) = modal_keys::action(picker.functions(), key) {
            match action {
                ExtensionAction::Help => {
                    let topic = if picker.path.is_some() {
                        HelpTopic::StringInput
                    } else {
                        HelpTopic::Extensions
                    };
                    picker.help = Some(Help::new(topic).with_bindings(picker.functions()));
                }
                ExtensionAction::Load => {
                    picker.path = Some(TextField::path());
                    picker.error = None;
                }
            }
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        }
        if let Some(path) = &mut picker.path {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) => {
                    picker.path = None;
                    picker.error = None;
                }
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    match read_manifest(Path::new(&path.text())).and_then(|input| {
                        self.extensions
                            .register(&input)
                            .map_err(|error| error.to_string())
                    }) {
                        Ok(index) => {
                            path.remember(&mut self.extension_path_history);
                            picker.selected = index;
                            picker.path = None;
                            picker.error = None;
                        }
                        Err(error) => picker.error = Some(error),
                    }
                }
                _ if is_control_char(key, 'c') => {
                    picker.path = None;
                    picker.error = None;
                }
                _ => match path.edit(key) {
                    Ok(true) => picker.error = None,
                    Ok(false) => {}
                    Err(error) => picker.error = Some(error.into()),
                },
            }
        } else {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) => return UiAction::Continue,
                _ if is_control_char(key, 'c') => return UiAction::Continue,
                (KeyCode::Up, KeyModifiers::NONE) => {
                    picker.selected = picker.selected.saturating_sub(1);
                    picker.error = None;
                }
                (KeyCode::Down, KeyModifiers::NONE) => {
                    picker.selected =
                        (picker.selected + 1).min(self.extensions.len().saturating_sub(1));
                    picker.error = None;
                }
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    if let Some((_, operation)) = self.extensions.entry(picker.selected) {
                        let command = Command::RunExtension(operation);
                        let result = match operation {
                            Operation::FirstBlockByte => self
                                .editor
                                .dispatch(command)
                                .map(|_| ())
                                .map_err(|error| error.to_string()),
                            Operation::InvertBlock => self.apply_structural_edit(command),
                        };
                        match result {
                            Ok(()) => return UiAction::Continue,
                            Err(error) => picker.error = Some(error),
                        }
                    }
                }
                _ => {}
            }
        }
        self.dialog = Some(Dialog::Extensions(picker));
        UiAction::Continue
    }

    pub(super) fn extension_mouse(&mut self, event: MouseEvent, now: Instant) -> Option<UiAction> {
        let Some(Dialog::Extensions(picker)) = &mut self.dialog else {
            return None;
        };
        let code = match picker.pointer.gesture(event, now)? {
            ListGesture::Close => KeyCode::Esc,
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Select(index) => {
                picker.selected = index;
                picker.error = None;
                return Some(UiAction::Continue);
            }
            ListGesture::Activate(index) => {
                picker.selected = index;
                KeyCode::Enter
            }
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }
}

fn read_manifest(path: &Path) -> Result<String, String> {
    let source =
        FileSource::open(path).map_err(|error| escaped_text(&format!("Manifest: {error}")))?;
    if source.len() > MAX_MANIFEST_BYTES as u64 {
        return Err(format!(
            "Extension manifests are limited to {MAX_MANIFEST_BYTES} bytes"
        ));
    }
    let mut input = vec![0; source.len() as usize];
    Document::new(source)
        .read_at(FileOffset::new(0), &mut input)
        .map_err(|error| escaped_text(&format!("Manifest: {error}")))?;
    String::from_utf8(input).map_err(|_| "Extension manifest must be UTF-8".into())
}
