//! Keyboard fallback for the versioned application command schema.

use hiewbie_core::{ByteSource, COMMANDS, Command, CommandInfo, ViewMode, resolve_command};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;
use serde_json::Map;

use super::field::{Field, check_paste};
use super::render::{FOCUSED_ROW, PANEL, dialog_surface_layout, render_edit_field, row};
use super::{Dialog, Help, Ui, UiAction, escaped_text, is_control_char, unsafe_terminal_character};

const FILTER_LIMIT: usize = 80;
const ARGUMENT_LIMIT: usize = 32 * 1024;

pub(super) enum IndexReturn {
    Help(Help),
    Layers(super::key_hints::KeyHints),
}

impl IndexReturn {
    fn restore(self) -> Dialog {
        match self {
            Self::Help(help) => Dialog::Help(help),
            Self::Layers(hints) => Dialog::KeyHints(hints),
        }
    }
}

pub(super) struct CommandIndex {
    origin: IndexReturn,
    filter: Field<char>,
    selected: usize,
    arguments: Option<Field<char>>,
    error: Option<String>,
}

impl CommandIndex {
    pub(super) fn new(origin: IndexReturn) -> Self {
        Self {
            origin,
            filter: Field::default(),
            selected: 0,
            arguments: None,
            error: None,
        }
    }

    fn entries(&self) -> impl Iterator<Item = &'static CommandInfo> + Clone + use<> {
        let filter = self.filter.text().to_ascii_lowercase();
        COMMANDS
            .iter()
            .filter(move |info| info.id.contains(&filter))
    }

    pub(super) fn paste_limit(&self) -> usize {
        if self.arguments.is_some() {
            ARGUMENT_LIMIT
        } else {
            FILTER_LIMIT
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        let limit = self.paste_limit();
        self.error = data
            .and_then(|text| {
                check_paste(text, limit)?;
                if let Some(arguments) = &mut self.arguments {
                    arguments.put_text(text, limit)
                } else {
                    self.filter.put_text(text, limit)?;
                    self.selected = 0;
                    Ok(())
                }
            })
            .err()
            .map(str::to_owned);
    }

    fn arguments(&self) -> Result<Map<String, serde_json::Value>, String> {
        let text = self
            .arguments
            .as_ref()
            .map_or_else(String::new, Field::text);
        if text.trim().is_empty() {
            Ok(Map::new())
        } else {
            serde_json::from_str(&text)
                .map_err(|error| format!("Arguments need a JSON object: {error}"))
        }
    }

    fn edit(&mut self, key: KeyEvent) {
        let limit = self.paste_limit();
        let field = self.arguments.as_mut().unwrap_or(&mut self.filter);
        if !field.edits(key)
            && let KeyCode::Char(ch) = key.code
            && (key.modifiers - KeyModifiers::SHIFT).is_empty()
            && !unsafe_terminal_character(ch)
        {
            self.error = field.type_char(ch, limit).err().map(str::to_owned);
        }
        if self.arguments.is_none() {
            self.selected = 0;
        }
    }
}

impl<S: ByteSource> Ui<S> {
    fn catalog_unavailable(&self, id: &str) -> Option<&'static str> {
        let editing = self.editor.is_editing();
        let current_view = self.editor.mode();
        let fixed_block = self
            .editor
            .block_selection()
            .is_some_and(|block| !block.is_marking);
        match id {
            "edit.begin" if self.recovery_on_open => Some("Resolve the save recovery and reopen"),
            "edit.begin" if editing => Some("An edit transaction is already active"),
            "edit.begin" | "edit.insert-fill" | "block.delete" | "block.copy" | "block.move"
            | "block.fill" | "block.import" | "repair.pe-checksum"
                if self.editor.is_read_only() =>
            {
                Some("The document is read-only")
            }
            "edit.write-byte"
            | "edit.restore-byte"
            | "edit.restore-previous-byte"
            | "edit.undo"
            | "edit.redo"
            | "edit.delete-bytes"
            | "edit.truncate"
            | "edit.discard"
            | "edit.write-integer"
            | "file.save"
                if !editing =>
            {
                Some("Begin an edit transaction first")
            }
            "edit.open-assembly" | "edit.nop-instruction"
                if !editing || current_view != ViewMode::Code =>
            {
                Some("Available during Decode editing")
            }
            "file.browse"
            | "file.history"
            | "file.next-recent"
            | "file.arguments"
            | "file.previous-argument"
            | "file.next-argument"
                if editing =>
            {
                Some("Finish the edit transaction first")
            }
            "block.export"
            | "block.fill"
            | "block.delete"
            | "block.copy"
            | "block.move"
            | "block.goto-boundary"
                if !fixed_block =>
            {
                Some("Finish marking a block first")
            }
            "view.open-display-base"
            | "view.set-display-base"
            | "block.export"
            | "block.fill"
            | "block.import"
            | "block.delete"
            | "block.copy"
            | "block.move"
                if current_view == ViewMode::Text =>
            {
                Some("Available in Hex or Decode")
            }
            _ => None,
        }
    }

    pub(super) fn command_index_key(
        &mut self,
        mut index: Box<CommandIndex>,
        key: KeyEvent,
    ) -> UiAction {
        index.error = None;
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if index.arguments.take().is_none() {
                self.dialog = Some(index.origin.restore());
                return UiAction::Continue;
            }
        } else {
            match (key.code, key.modifiers, index.arguments.is_none()) {
                (KeyCode::Up, KeyModifiers::NONE, true) => {
                    index.selected = index.selected.saturating_sub(1);
                }
                (KeyCode::Down, KeyModifiers::NONE, true) => {
                    let last = index.entries().count().saturating_sub(1);
                    index.selected = (index.selected + 1).min(last);
                }
                (KeyCode::Enter, KeyModifiers::NONE, _) => {
                    if let Some(info) = index.entries().nth(index.selected) {
                        if let Some(reason) = self.catalog_unavailable(info.id) {
                            index.error = Some(reason.to_owned());
                        } else if !info.arguments.is_empty() && index.arguments.is_none() {
                            index.arguments = Some(Field::new(vec!['{', '}']));
                        } else {
                            let result = index.arguments().and_then(|arguments| {
                                let command = resolve_command(info.id, &arguments)
                                    .map_err(|error| error.to_string())?;
                                self.run_index_command(command)
                            });
                            match result {
                                Ok(action) => return action,
                                Err(error) => index.error = Some(error),
                            }
                        }
                    }
                }
                _ => index.edit(key),
            }
        }
        self.dialog = Some(Dialog::CommandIndex(index));
        UiAction::Continue
    }

    fn run_index_command(&mut self, command: Command) -> Result<UiAction, String> {
        if self.pending_nibble.is_some()
            && !matches!(
                command,
                Command::DiscardEdit
                    | Command::RestoreByte
                    | Command::RestorePreviousByte
                    | Command::ExportScreen
                    | Command::OpenCalculator
            )
        {
            return Err("Complete the pending Hex byte or use Backspace in the editor".into());
        }
        self.capture_navigation_viewport();
        let action = match command {
            Command::BeginEdit => self.begin_edit(),
            Command::DiscardEdit => self.cancel_or_exit(),
            Command::Save => self.save(),
            Command::Truncate => self.confirm_truncate(),
            Command::DeleteBlock => self.confirm_delete_block(),
            Command::TransferBlock {
                transfer,
                placement,
            } => self.confirm_block_transfer_at(transfer, placement),
            Command::InsertFill { length, .. } | Command::DeleteBytes(length) => {
                let (title, verb) = match command {
                    Command::InsertFill { .. } => (" Insert ", "Insert"),
                    _ => (" Delete ", "Delete"),
                };
                self.dialog = Some(Dialog::Resize(super::ResizeConfirmation {
                    command,
                    title,
                    detail: format!(
                        "{verb} {length:X}h bytes at {:X}h?",
                        self.editor.cursor().get()
                    ),
                }));
                UiAction::Continue
            }
            _ => self
                .dispatch_checked(command)
                .map_err(|error| error.to_string())?,
        };
        Ok(if action == UiAction::CaptureScreen {
            UiAction::CaptureEditorScreen
        } else {
            action
        })
    }

    pub(super) fn render_command_index(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        index: &CommandIndex,
    ) -> Rect {
        let surface = dialog_surface_layout(frame, area, 76, 18, " Commands ", PANEL);
        let body = surface.content;
        if body.height < 4 {
            return surface.close;
        }
        let entries = index.entries();
        let selected = entries.clone().nth(index.selected);
        let (label, field) = index
            .arguments
            .as_ref()
            .map_or(("Filter", &index.filter), |field| ("JSON", field));
        let field_line = row(body, 0);
        frame.render_widget(Paragraph::new(label).style(PANEL), field_line);
        if field_line.width > 7 {
            render_edit_field(
                frame,
                Rect::new(field_line.x + 7, field_line.y, field_line.width - 7, 1),
                &field.text(),
                Some(field.caret()),
                FOCUSED_ROW,
                false,
            );
        }
        let rows = usize::from(body.height - 3);
        if let Some(arguments) = index.arguments.as_ref().and(selected) {
            frame.render_widget(Paragraph::new(arguments.id).style(PANEL), row(body, 1));
            for (offset, arg) in arguments.arguments.iter().take(rows - 1).enumerate() {
                let requirement = if arg.required { "required" } else { "optional" };
                let kind = if arg.choices.is_empty() {
                    arg.kind.to_owned()
                } else {
                    arg.choices.join(" / ")
                };
                let text = format!("{} ({requirement})  {kind}", arg.name);
                frame.render_widget(
                    Paragraph::new(text).style(PANEL),
                    row(body, offset as u16 + 2),
                );
            }
        } else {
            let first = (index.selected + 1).saturating_sub(rows);
            for (visible, info) in entries.skip(first).take(rows).enumerate() {
                let style = if first + visible == index.selected {
                    FOCUSED_ROW
                } else {
                    PANEL
                };
                let detail = self
                    .catalog_unavailable(info.id)
                    .unwrap_or(info.description);
                let text = format!("{:<28} {detail}", info.id);
                frame.render_widget(
                    Paragraph::new(text).style(style),
                    row(body, visible as u16 + 1),
                );
            }
            if selected.is_none() {
                frame.render_widget(
                    Paragraph::new("No matching commands").style(PANEL),
                    row(body, 1),
                );
            }
        }
        if let Some(error) = &index.error {
            frame.render_widget(
                Paragraph::new(escaped_text(error)).style(PANEL),
                row(body, body.height - 2),
            );
        }
        let hints = if index.arguments.is_some() {
            "Enter Run  Esc Back"
        } else {
            "Type to filter  ↑/↓ Select  Enter Open or Run  Esc Back"
        };
        frame.render_widget(
            Paragraph::new(hints).style(PANEL),
            row(body, body.height - 1),
        );
        surface.close
    }
}
