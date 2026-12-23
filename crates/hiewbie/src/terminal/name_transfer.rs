//! The Names file keys of HIEW 8.63: F10 Load and F11 Store for binary
//! `.names` files, F12 Import and Shift+F12 Export for NAMET text. Each opens
//! HIEW's path prompt. Linker maps go through hiewbie's review.

use std::path::{Path, PathBuf};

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
    layout::{Margin, Rect},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    Dialog, Ui, UiAction, annotations, escaped_native_name, escaped_text,
    field::TextField,
    help::{Help, HelpTopic},
    is_control_char,
    modal_keys::{self, Bar, Binding},
    render::{ACTIVE_SEARCH_FIELD, PANEL, bottom_title_surface, dialog_surface, render_edit_field},
};
use crate::settings::cursor::CaretMode;

/// The four Names file keys.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Transfer {
    /// F10: replace the names and comments with a binary `.names` file.
    Load,
    /// F11: write the names and comments to a binary `.names` file.
    Store,
    /// F12: add the records of a NAMET file.
    Import,
    /// Shift+F12: write the names and comments as NAMET text.
    Export,
}

impl Transfer {
    /// HIEW 8.63 remembers one path for F10 and F11 and another for F12 and
    /// Shift+F12.
    pub(super) fn memory(self) -> usize {
        match self {
            Self::Load | Self::Store => 0,
            Self::Import | Self::Export => 1,
        }
    }

    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Load | Self::Store => "names",
            Self::Import | Self::Export => "namet",
        }
    }
}

/// What Enter in the path prompt asks for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Request {
    pub(super) transfer: Transfer,
    /// The path as typed, which HIEW 8.63 quotes in its messages.
    pub(super) typed: String,
    /// The typed path resolved in the folder under the field.
    pub(super) path: PathBuf,
    /// F8 asked to save the names: clear them after the store.
    pub(super) then_clear: bool,
    /// The Export menu chose Overwrite.
    pub(super) replace: bool,
}

pub(super) enum PromptAction {
    Continue,
    Cancel,
    Browse,
    Submit(Request),
}

/// HIEW 8.63 lists the folder on F9. Its Export prompt shows no key, but F9
/// lists the folder there too.
const KEYS: &[Binding<()>] =
    &[Binding::new(9, "Files", ()).documented("Choose the Names file in a file list")];

/// The one-line path prompt of the four keys: 70 by 5 cells, the field 62
/// cells wide, the current folder in the lower border.
pub(super) struct Prompt {
    pub(super) transfer: Transfer,
    field: TextField,
    folder: Option<PathBuf>,
    pub(super) then_clear: bool,
    /// Whether a key has reached the prompt. HIEW 8.63 opens Export with a
    /// blank bar and shows `9Files` after the first key.
    touched: bool,
}

impl Prompt {
    /// The path entered last for this key's file kind, or else the document
    /// path with the key's extension. The first typed character replaces it.
    pub(super) fn new(
        transfer: Transfer,
        remembered: Option<&str>,
        document: &Path,
        folder: Option<PathBuf>,
    ) -> Self {
        let proposed = std::path::absolute(document)
            .unwrap_or_else(|_| document.to_owned())
            .with_extension(transfer.extension());
        let field = remembered
            .and_then(|path| TextField::prefilled_path(path).ok())
            .or_else(|| {
                proposed
                    .to_str()
                    .and_then(|path| TextField::prefilled_path(path).ok())
            })
            .unwrap_or_else(TextField::path);
        Self {
            transfer,
            field,
            folder,
            then_clear: false,
            touched: false,
        }
    }

    pub(super) fn functions(&self) -> &'static [Binding<()>] {
        if self.transfer == Transfer::Export && !self.touched {
            &[]
        } else {
            KEYS
        }
    }

    pub(super) fn draft(&self) -> PathBuf {
        PathBuf::from(self.field.text())
    }

    /// Puts the path chosen in the file list into the field, caret at the end.
    pub(super) fn finish_browsing(&mut self, chosen: Option<&Path>) {
        if let Some(field) = chosen
            .and_then(Path::to_str)
            .and_then(|path| TextField::prefilled_path(path).ok())
        {
            self.field = field;
        }
        // Typing after the file list extends the path.
        self.field.keep_prefill();
        self.touched = true;
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        // HIEW 8.63 leaves the field as it is when the text does not fit.
        let typed = matches!(data, Ok(text) if !text.is_empty());
        if self.field.paste(data).is_ok() && typed {
            self.touched = true;
        }
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.field.caret_mode()
    }

    pub(super) fn paste_limit(&self) -> usize {
        self.field.limit()
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> PromptAction {
        if is_control_char(key, 'c')
            || (key.code, key.modifiers) == (KeyCode::Esc, KeyModifiers::NONE)
        {
            return PromptAction::Cancel;
        }
        self.touched = true;
        if matches!(modal_keys::action(KEYS, key), Some(Ok(()))) {
            self.field.keep_prefill();
            return PromptAction::Browse;
        }
        if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
            let typed = self.field.text();
            let path = PathBuf::from(&typed);
            let path = match &self.folder {
                Some(folder) if !path.is_absolute() => folder.join(path),
                _ => path,
            };
            return PromptAction::Submit(Request {
                transfer: self.transfer,
                typed,
                path,
                then_clear: self.then_clear,
                replace: false,
            });
        }
        if !matches!(self.field.edit(key), Ok(true)) {
            // A key that does not edit keeps the path for typing after it.
            self.field.keep_prefill();
        }
        PromptAction::Continue
    }

    /// Returns the close box.
    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) -> Rect {
        let folder = self.folder.as_deref().map_or_else(String::new, |folder| {
            escaped_native_name(folder.as_os_str())
        });
        // The folder is centered between the corners and cut on the right.
        let room = usize::from(area.width.min(70).saturating_sub(6));
        let folder: String = folder.chars().take(room).collect();
        let surface = bottom_title_surface(frame, area, 70, 5, Line::raw(folder).centered(), PANEL);
        let body = surface.content.inner(Margin::new(1, 0));
        if !body.is_empty() {
            let text = self.field.text();
            let caret = self.field.active_caret();
            render_edit_field(frame, body, &text, caret, ACTIVE_SEARCH_FIELD, true);
            // HIEW 8.63 marks a path that starts left of the field.
            let before: String = text.chars().take(caret.unwrap_or(usize::MAX)).collect();
            if Span::raw(escaped_text(&before)).width() >= usize::from(body.width) {
                frame.render_widget(
                    Paragraph::new("<").style(PANEL),
                    Rect::new(body.x - 1, body.y, 1, 1),
                );
            }
        }
        surface.close
    }
}

/// hiewbie's review of a linker map before F12 Import adds it.
pub(super) struct Panel {
    preview: Box<NamePreview>,
    first: usize,
    error: String,
    pub(super) help: Option<Help>,
}

#[derive(Clone, Copy)]
enum Action {
    Help,
    Apply(ImportChoice),
}

const REVIEW_KEYS: &[Binding<Action>] = &[
    Binding::help_key(Action::Help),
    Binding::new(2, "Merge", Action::Apply(ImportChoice::Merge))
        .documented("Merge the reviewed names and comments"),
    Binding::new(3, "Replac", Action::Apply(ImportChoice::Replace))
        .documented("Replace all names and comments with the reviewed entries"),
];

impl Panel {
    pub(super) fn review(preview: NamePreview) -> Self {
        Self {
            preview: Box::new(preview),
            first: 0,
            error: String::new(),
            help: None,
        }
    }

    pub(super) fn render_functions(&self, frame: &mut Frame<'_>, area: Rect) {
        modal_keys::render(frame, area, REVIEW_KEYS, Bar::Wide);
    }

    pub(super) fn apply_preview(&self) -> &NamePreview {
        &self.preview
    }

    pub(super) fn error(&mut self, error: impl ToString) {
        self.error = error.to_string();
    }

    fn key(&mut self, key: KeyEvent) -> Option<UiAction> {
        let Some(key) = Help::route_key(&mut self.help, key) else {
            return Some(UiAction::Continue);
        };
        if let Some(Ok(action)) = modal_keys::action(REVIEW_KEYS, key) {
            return Some(match action {
                Action::Help => {
                    self.help =
                        Some(Help::new(HelpTopic::NamesTransferReview).with_bindings(REVIEW_KEYS));
                    UiAction::Continue
                }
                Action::Apply(choice) => UiAction::ApplyNames(choice),
            });
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return None;
        }
        let preview = &mut self.preview;
        let count = preview.rows().len();
        let last = (count + preview.skipped_map_names().len()).saturating_sub(1);
        if key.modifiers == KeyModifiers::NONE {
            match key.code {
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
        Some(UiAction::Continue)
    }

    pub(super) fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let body = dialog_surface(frame, area, 76, 15, " Import linker map ", PANEL);
        let preview = &self.preview;
        let mut lines = vec![
            Line::raw(format!(
                "{} records · {} existing names or comments",
                preview.rows().len(),
                preview.replaced_text_count(),
            )),
            Line::raw("F1 Help · Esc Cancel"),
        ];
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
            let location = anchor.offset.map_or_else(
                || "[virtual]".to_owned(),
                |offset| format!("file {offset:X}"),
            );
            Line::raw(format!(
                "{domain} {:016X} · {location} · {marker}{}",
                anchor.address,
                escaped_text(value.text().unwrap_or_default()),
            ))
        });
        let skipped_rows = skipped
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
        if !self.error.is_empty() {
            lines.push(Line::raw(escaped_text(&self.error)));
        }
        frame.render_widget(Paragraph::new(lines).style(PANEL), body);
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn name_transfer_key(&mut self, mut panel: Panel, key: KeyEvent) -> UiAction {
        if let Some(action) = panel.key(key) {
            self.dialog = Some(Dialog::NameTransfer(Box::new(panel)));
            action
        } else {
            self.dialog = Some(Dialog::Annotations(annotations::Panel::list(0)));
            UiAction::Continue
        }
    }
}
