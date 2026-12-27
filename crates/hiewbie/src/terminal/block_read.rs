use std::path::{Path, PathBuf};

use hiewbie::file::ImportMode;
use hiewbie_core::{ByteSource, FileOffset, formats::FileRange, parse_goto};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::field::{History, TextField};
use super::modal_keys::{self, Binding};
use super::render::{PANEL, dialog_surface, row};
use super::{
    Dialog, Help, HelpTopic, Ui, UiAction, escaped_native_name, escaped_text, is_control_char,
};
use crate::settings::cursor::CaretMode;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct ImportRequest {
    pub source: ImportSource,
    pub mode: ImportMode,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum ImportSource {
    Path {
        path: PathBuf,
        start: FileOffset,
        len: Option<u64>,
    },
    Previous,
}

#[derive(Clone, Copy)]
pub(super) enum ReadCommand {
    Help,
    Previous,
    Xor,
}

const READ_HELP: Binding<ReadCommand> = Binding::help_key(ReadCommand::Help);
const PREVIOUS_BLOCK: Binding<ReadCommand> = Binding::new(2, "PrevBlk", ReadCommand::Previous)
    .documented("Review the marked block from the previous file");
const NO_PREVIOUS_BLOCK: &str = "No completed mark from the previous file";
const XOR: Binding<ReadCommand> = Binding::new(8, "Xor", ReadCommand::Xor)
    .documented("Switch XOR of the source with the bytes at the cursor");
const READ_KEYS: &[Binding<ReadCommand>] = &[READ_HELP, XOR];
const PREVIOUS_BLOCK_KEYS: &[Binding<ReadCommand>] = &[READ_HELP, PREVIOUS_BLOCK, XOR];

pub(super) struct BlockRead {
    fields: [TextField; 3],
    focus: usize,
    mode: ImportMode,
    destination: FileOffset,
    reviewed: Option<(FileRange, u64)>,
    previous_label: Option<(String, String)>,
    using_previous: bool,
    error: Option<String>,
    pub(super) help: Option<Help>,
}

impl BlockRead {
    pub(super) fn new(destination: FileOffset, insert: bool, previous: Option<&Path>) -> Self {
        Self {
            fields: [TextField::path(), TextField::number(), TextField::number()],
            focus: 0,
            mode: if insert {
                ImportMode::Insert
            } else {
                ImportMode::Overwrite
            },
            destination,
            reviewed: None,
            previous_label: previous.map(|path| {
                let filename = escaped_native_name(path.file_name().unwrap_or(path.as_os_str()));
                (
                    format!("  Previous file: {filename}"),
                    escaped_native_name(path.as_os_str()),
                )
            }),
            using_previous: false,
            error: None,
            help: None,
        }
    }

    pub(super) fn reviewing(&self) -> bool {
        self.reviewed.is_some()
    }

    fn request(&self) -> Result<ImportRequest, String> {
        let [path, offset, len] = &self.fields;
        if path.is_empty() {
            return Err("Enter the input file path".into());
        }
        Ok(ImportRequest {
            source: ImportSource::Path {
                path: PathBuf::from(path.text()),
                start: number(&offset.text())?.map_or(FileOffset::new(0), FileOffset::new),
                len: number(&len.text())?,
            },
            mode: self.mode,
        })
    }

    pub(super) fn functions(&self) -> &'static [Binding<ReadCommand>] {
        if self.help.is_some() || self.fields[self.focus].browsing_history() {
            &[]
        } else if self.reviewing() {
            &[READ_HELP]
        } else if self.previous_label.is_some() {
            PREVIOUS_BLOCK_KEYS
        } else {
            READ_KEYS
        }
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.has_caret().then(|| self.fields[self.focus].limit())
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.fields[self.focus].caret_mode()
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && !self.reviewing() && !self.fields[self.focus].browsing_history()
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.has_caret() {
            self.error = self.fields[self.focus].paste(data).err().map(str::to_owned);
        }
    }

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        progress: Option<&str>,
        histories: &[History<String>; 3],
    ) {
        // The window fits its five rows. The keys are in F1 and on the bar.
        let content = dialog_surface(
            frame,
            area,
            70,
            9,
            Line::from(" Read block ").centered(),
            PANEL,
        );
        let mode = match self.mode {
            ImportMode::Overwrite => "Overwrite",
            ImportMode::Insert => "Insert",
            ImportMode::Xor => "XOR",
        };
        let destination = format!("  At file offset {:08X}   {mode}", self.destination.get());
        let summary = match self.reviewed {
            Some((range, file_size)) => format!(
                "  Source: {:08X} + {:08X}  |  File size: {file_size:08X}",
                range.offset.get(),
                range.len
            ),
            None => "  Hex offset and length | Blank length reads to EOF".into(),
        };
        let source_lines = match &self.previous_label {
            Some((name, path)) if self.using_previous => [name.as_str(), path.as_str(), ""],
            _ => ["        File:", "      Offset:", "      Length:"],
        };
        for (index, label) in [
            destination.as_str(),
            source_lines[0],
            source_lines[1],
            source_lines[2],
            progress.or(self.error.as_deref()).unwrap_or(&summary),
        ]
        .into_iter()
        .take(usize::from(content.height))
        .enumerate()
        {
            frame.render_widget(
                Paragraph::new(label).style(PANEL),
                row(content, index as u16),
            );
        }
        if self.using_previous {
            return;
        }
        for (index, input) in self.fields.iter().enumerate() {
            if content.height <= index as u16 + 1 || content.width <= 14 {
                continue;
            }
            let active = !self.reviewing() && index == self.focus;
            input.render(
                frame,
                Rect::new(
                    content.x + 14,
                    content.y + index as u16 + 1,
                    content.width - 14,
                    1,
                ),
                active,
                true,
            );
        }
        self.fields[self.focus].render_history(frame, area, &histories[self.focus]);
    }
}

fn number(input: &str) -> Result<Option<u64>, String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    if input.starts_with(['+', '-', '.', '*']) {
        return Err("Use an unsigned file offset or length".into());
    }
    parse_goto(input, FileOffset::new(0), u64::MAX)
        .map(|offset| Some(offset.get()))
        .map_err(|error| error.to_string())
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn block_read_key(&mut self, mut form: BlockRead, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut form.help, key) else {
            self.dialog = Some(Dialog::BlockRead(form));
            return UiAction::Continue;
        };
        if !form.reviewing()
            && form.fields[form.focus].history_key(key, &self.block_read_histories[form.focus])
        {
            self.dialog = Some(Dialog::BlockRead(form));
            return UiAction::Continue;
        }
        let commands = [
            PREVIOUS_BLOCK.disabled_if(form.previous_label.is_none(), NO_PREVIOUS_BLOCK),
            XOR,
        ];
        if modal_keys::action(&[READ_HELP], key).is_some() {
            form.help = Some(if form.reviewing() {
                Help::new(HelpTopic::BlockReadReview)
            } else {
                Help::new(HelpTopic::BlockRead).with_bindings(&commands)
            });
            self.dialog = Some(Dialog::BlockRead(form));
            return UiAction::Continue;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return UiAction::CancelBlockImport;
        }
        let action = if form.reviewing() {
            if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                UiAction::StartBlockImport
            } else {
                UiAction::Continue
            }
        } else {
            form.error = None;
            match (key.code, key.modifiers) {
                _ if let Some(command) = modal_keys::action(&commands, key) => match command {
                    Ok(ReadCommand::Previous) => {
                        form.using_previous = true;
                        let mode = form.mode;
                        self.dialog = Some(Dialog::BlockRead(form));
                        return UiAction::ReviewBlockImport(ImportRequest {
                            source: ImportSource::Previous,
                            mode,
                        });
                    }
                    Ok(ReadCommand::Xor) => {
                        form.mode = match form.mode {
                            ImportMode::Xor => ImportMode::Overwrite,
                            _ => ImportMode::Xor,
                        };
                    }
                    Ok(ReadCommand::Help) => {}
                    Err(reason) => form.error = Some(reason.into()),
                },
                (KeyCode::Enter, KeyModifiers::NONE) if form.focus == 2 => match form.request() {
                    Ok(request) => {
                        self.dialog = Some(Dialog::BlockRead(form));
                        return UiAction::ReviewBlockImport(request);
                    }
                    Err(error) => form.error = Some(escaped_text(&error)),
                },
                (KeyCode::Enter | KeyCode::Tab | KeyCode::Down, KeyModifiers::NONE) => {
                    form.focus = (form.focus + 1) % 3;
                }
                (KeyCode::Up, KeyModifiers::NONE) | (KeyCode::BackTab, KeyModifiers::SHIFT) => {
                    form.focus = (form.focus + 2) % 3;
                }
                (KeyCode::Insert, KeyModifiers::NONE)
                | (KeyCode::Char('b' | 'B'), KeyModifiers::CONTROL) => {
                    // XOR needs the bytes that are there, so insertion ends it.
                    form.mode = match form.mode {
                        ImportMode::Overwrite | ImportMode::Xor => ImportMode::Insert,
                        ImportMode::Insert => ImportMode::Overwrite,
                    };
                }
                _ => {
                    let field_key =
                        if (key.code, key.modifiers) == (KeyCode::Insert, KeyModifiers::CONTROL) {
                            KeyEvent::new(KeyCode::Insert, KeyModifiers::NONE)
                        } else {
                            key
                        };
                    if let Err(error) = form.fields[form.focus].edit(field_key) {
                        form.error = Some(error.into());
                    }
                }
            }
            UiAction::Continue
        };
        self.dialog = Some(Dialog::BlockRead(form));
        action
    }

    pub(super) fn review_block_import(
        &mut self,
        range: FileRange,
        file_size: u64,
        destination: FileOffset,
    ) {
        if let Some(Dialog::BlockRead(form)) = &mut self.dialog {
            form.reviewed = Some((range, file_size));
            form.destination = destination;
            form.error = None;
        }
    }

    pub(super) fn block_import_failed(&mut self, error: impl AsRef<str>) {
        self.import_in_progress = false;
        if let Some(Dialog::BlockRead(form)) = &mut self.dialog {
            form.reviewed = None;
            form.using_previous = false;
            form.error = Some(escaped_text(error.as_ref()));
        }
    }
}

impl Ui<hiewbie::file::FileSource> {
    pub(super) fn complete_block_import(
        &mut self,
        result: Result<hiewbie::file::PreparedBlockImport, hiewbie::file::SaveError>,
    ) {
        let prepared = match result {
            Ok(prepared) => prepared,
            Err(hiewbie::file::SaveError::Canceled) => {
                self.import_in_progress = false;
                self.dialog = None;
                self.notice("Block import canceled");
                return;
            }
            Err(error) => {
                self.block_import_failed(error.to_string());
                return;
            }
        };
        let old_len = self.editor.document().len();
        let imported = prepared.imported_bytes();
        if let Err(error) = prepared.apply(&mut self.editor) {
            self.block_import_failed(error.to_string());
            return;
        }
        self.import_in_progress = false;
        if let Some(Dialog::BlockRead(form)) = self.dialog.take()
            && !form.using_previous
        {
            for (field, history) in form.fields.iter().zip(&mut self.block_read_histories) {
                field.remember(history);
            }
        }
        if old_len != self.editor.document().len() {
            self.reset_structural_view();
        }
        self.clear_hex_entry();
        self.entry_column = super::EntryColumn::Hex;
        self.file_access = super::FileAccess::Write;
        self.notice(format!(
            "Staged {imported} imported bytes | F9 saves | Esc discards"
        ));
    }
}
