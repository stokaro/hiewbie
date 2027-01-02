//! Keyboard fallback for the versioned application command schema.

use std::collections::HashMap;

use hiewbie_core::extensions::{Catalog, RegisteredExtensionCommand};
use hiewbie_core::{
    ByteSource, COMMANDS, Command, CommandExample, CommandInfo, TaskText, ViewControl, ViewMode,
    command_example, command_info, order_answers, resolve_command,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use serde_json::Map;

use super::field::{History, TextField};
use super::list_window::{
    INACTIVE_ROW, ListWindow, ROW, child_width, first_row, render_row, text_width,
};
use super::modal_keys::{self, Binding};
use super::render::{
    ACTIVE_SEARCH_FIELD, DialogSurface, FOCUSED_ROW, HEADER, PANEL, dialog_surface_layout,
    list_surface_layout, popup, render_edit_field, row,
};
use super::symbol_info::wrap;
use super::{Dialog, Help, HelpTopic, Ui, UiAction, escaped_text, is_control_char};
use crate::settings::cursor::CaretMode;

#[derive(Clone, Copy)]
pub(super) enum IndexFunction {
    Help,
    Steps,
}

const HELP: Binding<IndexFunction> = Binding::help_key(IndexFunction::Help);
const STEPS: Binding<IndexFunction> = Binding::new(2, "Steps", IndexFunction::Steps)
    .documented("Show how the selected command does a task, step by step");

#[derive(Default)]
pub(super) struct CommandHistory {
    filters: History<String>,
    arguments: History<AcceptedArguments>,
}

#[derive(PartialEq)]
struct AcceptedArguments {
    id: String,
    json: String,
}

impl CommandHistory {
    fn arguments_for(&self, id: &str) -> History<String> {
        let mut history = History::default();
        for entry in self.arguments.iter().rev().filter(|entry| entry.id == id) {
            history.remember(entry.json.clone());
        }
        history
    }
}

/// The rows below the list with the ID and the text of the selected command.
const DESCRIPTION_ROWS: u16 = 2;

/// Where the columns of a row start, after a name of up to 35 characters.
const KEY_COLUMN: usize = 36;
const ID_COLUMN: usize = 46;
/// Where the fields start, after their labels.
const FILTER_COLUMN: u16 = 7;
const JSON_COLUMN: u16 = 5;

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
    /// Why a command does not work now. Rendering is read-only, so this is
    /// checked once on open, and again for the selected command on Enter.
    unavailable: HashMap<String, String>,
    /// The function keys of the view behind the window.
    keys: HashMap<&'static str, String>,
    /// The steps of the selected command are in place of the list.
    steps: bool,
    filter: TextField,
    selected: usize,
    arguments: Option<TextField>,
    argument_choices: History<String>,
    pub(super) help: Option<Help>,
    error: Option<String>,
}

impl CommandIndex {
    pub(super) fn new<S: ByteSource>(ui: &mut Ui<S>, origin: IndexReturn) -> Self {
        ui.discover_extensions_once();
        let ids = ui
            .extensions
            .commands()
            .map(|entry| entry.id())
            .chain(COMMANDS.iter().map(|info| info.id.to_owned()))
            .collect::<Vec<_>>();
        let unavailable = ids
            .into_iter()
            .filter_map(|id| ui.catalog_unavailable(&id).map(|reason| (id, reason)))
            .collect();
        Self {
            origin,
            unavailable,
            keys: ui.command_keys(),
            steps: false,
            filter: TextField::command_filter(),
            selected: 0,
            arguments: None,
            argument_choices: History::default(),
            help: None,
            error: None,
        }
    }

    fn entries<'a>(&self, extensions: &'a Catalog) -> Vec<IndexEntry<'a>> {
        let mut entries: Vec<_> = COMMANDS.iter().map(IndexEntry::BuiltIn).collect();
        entries.extend(extensions.commands().map(IndexEntry::Extension));
        let filter = self.filter.text();
        if filter.trim().is_empty() {
            entries.sort_by_cached_key(|entry| entry.id());
            return entries;
        }
        let mut answers: Vec<_> = entries
            .into_iter()
            .filter_map(|entry| Some((entry.text(&entry.id()).find(&filter)?, entry)))
            .collect();
        order_answers(
            &mut answers,
            |entry| !self.unavailable.contains_key(&entry.id()),
            |entry| entry.name(),
        );
        answers.into_iter().map(|(_, entry)| entry).collect()
    }

    fn example(&self, extensions: &Catalog) -> Option<&'static CommandExample> {
        let entries = self.entries(extensions);
        command_example(entries.get(self.selected)?.built_in()?.id)
    }

    pub(super) fn functions(&self, extensions: &Catalog) -> [Binding<IndexFunction>; 2] {
        let missing = self.example(extensions).is_none();
        [
            HELP,
            STEPS.disabled_if(missing, "The selected command has no example"),
        ]
    }

    fn key_label(&self, entry: IndexEntry<'_>) -> String {
        match entry {
            IndexEntry::BuiltIn(info) => self.keys.get(info.id).cloned(),
            IndexEntry::Extension(registered) => registered.command.shortcut.clone(),
        }
        .unwrap_or_default()
    }

    /// The steps with the names, keys and arguments of their commands, in a
    /// window over the list.
    fn render_steps(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        example: &CommandExample,
    ) -> DialogSurface {
        let mut lines = vec![
            example.task.to_owned(),
            format!("Before: {}", example.needs),
            String::new(),
        ];
        for (number, step) in example.steps.iter().enumerate() {
            let name = command_info(step.id).map_or(step.id, |info| info.name);
            let key = self.keys.get(step.id).map_or("", String::as_str);
            lines.push(format!("{} {name:<33} {key}", number + 1));
            lines.push(format!("  {} {}", step.id, step.arguments));
        }
        let width = child_width(area);
        let room = usize::from(width.saturating_sub(8)).max(1);
        let lines: Vec<_> = lines.iter().flat_map(|line| wrap(line, room)).collect();
        let surface = list_surface_layout(
            frame,
            area,
            popup(area, width, lines.len() as u16 + 4),
            Line::from(" Steps ").centered(),
            Line::default(),
        );
        let body = surface.content;
        for (line, text) in (0..body.height).zip(lines) {
            frame.render_widget(Paragraph::new(text).style(HEADER), row(body, line));
        }
        surface
    }

    /// The prompt for the arguments over the list, as the prompts of HIEW: the
    /// field and, below it, what the JSON object can have.
    fn render_arguments(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        field: &TextField,
        info: &CommandInfo,
    ) -> DialogSurface {
        let width = child_width(area);
        let room = usize::from(width.saturating_sub(8)).max(1);
        let mut lines = Vec::new();
        for argument in info.arguments {
            let requirement = if argument.required {
                "required"
            } else {
                "optional"
            };
            let kind = if argument.choices.is_empty() {
                argument.kind.to_owned()
            } else {
                argument.choices.join(" / ")
            };
            let text = format!("{} ({requirement})  {kind}", argument.name);
            lines.extend(wrap(&text, room));
        }
        // The reason stays visible when a small terminal has no room for both.
        if let Some(error) = &self.error {
            lines.splice(0..0, wrap(&escaped_text(error), room));
        }
        let surface = dialog_surface_layout(
            frame,
            area,
            width,
            lines.len() as u16 + 5,
            Line::from(format!(" {} ", info.id)).centered(),
            PANEL,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        if body.is_empty() {
            return surface;
        }
        let line = row(body, 0);
        frame.render_widget(Paragraph::new("JSON").style(PANEL), line);
        if line.width > JSON_COLUMN {
            render_edit_field(
                frame,
                Rect::new(line.x + JSON_COLUMN, line.y, line.width - JSON_COLUMN, 1),
                &field.text(),
                field.active_caret(),
                ACTIVE_SEARCH_FIELD,
                true,
            );
        }
        for (line, text) in (1..body.height).zip(lines) {
            frame.render_widget(Paragraph::new(text).style(PANEL), row(body, line));
        }
        surface
    }

    fn active_field(&self) -> &TextField {
        self.arguments.as_ref().unwrap_or(&self.filter)
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.active_field().caret_mode()
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        (self.has_functions() && !self.steps).then(|| self.active_field().limit())
    }

    /// Whether the window itself has the keys, and not its Help or a history.
    pub(super) fn has_functions(&self) -> bool {
        self.help.is_none() && !self.active_field().browsing_history()
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.paste_limit().is_none() {
            return;
        }
        let previous_filter = self.filter.text();
        let field = self.arguments.as_mut().unwrap_or(&mut self.filter);
        self.error = field.paste(data).err().map(str::to_owned);
        if self.filter.text() != previous_filter {
            self.selected = 0;
        }
    }

    fn arguments(&self) -> Result<Map<String, serde_json::Value>, String> {
        let text = self
            .arguments
            .as_ref()
            .map_or_else(String::new, TextField::text);
        if text.trim().is_empty() {
            Ok(Map::new())
        } else {
            serde_json::from_str(&text)
                .map_err(|error| format!("Arguments need a JSON object: {error}"))
        }
    }

    fn history_key(&mut self, key: KeyEvent, history: &CommandHistory) -> bool {
        if let Some(arguments) = &mut self.arguments {
            return arguments.history_key(key, &self.argument_choices);
        }
        self.filter.history_key(key, &history.filters)
    }

    fn edit(&mut self, key: KeyEvent) {
        let field = self.arguments.as_mut().unwrap_or(&mut self.filter);
        self.error = field.edit(key).err().map(str::to_owned);
    }

    fn remember(&self, history: &mut CommandHistory, id: &str) {
        self.filter.remember(&mut history.filters);
        if let Some(arguments) = &self.arguments
            && !arguments.is_empty()
        {
            history.arguments.remember(AcceptedArguments {
                id: id.into(),
                json: arguments.text(),
            });
        }
    }
}

#[derive(Clone, Copy)]
enum IndexEntry<'a> {
    BuiltIn(&'static CommandInfo),
    Extension(RegisteredExtensionCommand<'a>),
}

impl IndexEntry<'_> {
    fn id(self) -> String {
        match self {
            Self::BuiltIn(info) => info.id.into(),
            Self::Extension(registered) => registered.id(),
        }
    }

    fn name(&self) -> &str {
        match *self {
            Self::BuiltIn(info) => info.name,
            Self::Extension(registered) => &registered.command.name,
        }
    }

    fn description(&self) -> &str {
        match *self {
            Self::BuiltIn(info) => info.description,
            Self::Extension(registered) => &registered.command.description,
        }
    }

    fn text<'a>(&'a self, id: &'a str) -> TaskText<'a> {
        TaskText {
            id,
            name: self.name(),
            terms: match self {
                Self::BuiltIn(info) => info.terms,
                Self::Extension(_) => &[],
            },
            description: self.description(),
        }
    }

    fn built_in(self) -> Option<&'static CommandInfo> {
        match self {
            Self::BuiltIn(info) => Some(info),
            Self::Extension(_) => None,
        }
    }
}

fn shortcut_matches(shortcut: &str, key: KeyEvent) -> bool {
    let mut expected = KeyModifiers::NONE;
    let mut parts = shortcut.split('+').peekable();
    let mut code = None;
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            code = Some(part);
            break;
        }
        expected |= match part {
            "Shift" => KeyModifiers::SHIFT,
            "Ctrl" => KeyModifiers::CONTROL,
            "Alt" => KeyModifiers::ALT,
            _ => return false,
        };
    }
    if key.modifiers != expected {
        return false;
    }
    match (code, key.code) {
        (Some(text), KeyCode::Char(character)) => {
            let mut chars = text.chars();
            chars
                .next()
                .is_some_and(|expected| expected.eq_ignore_ascii_case(&character))
                && chars.next().is_none()
        }
        (Some(text), KeyCode::F(slot)) => text == format!("F{slot}"),
        _ => false,
    }
}

impl<S: ByteSource> Ui<S> {
    /// Run one unambiguous extension shortcut after built-in bindings have
    /// had their chance. The full command ID still goes through the same
    /// applicability and dispatch path as the searchable command index.
    pub(super) fn extension_shortcut(&mut self, key: KeyEvent) -> Option<UiAction> {
        if self.shortcut_commands(key).is_empty() {
            return None;
        }
        // A plugin that claims the file loads alone. Its command can need a
        // service of another one, a saved decision, or share its key.
        self.discover_extensions_once();
        let matches = self.shortcut_commands(key);
        if matches.len() != 1 {
            self.notice("Extension shortcut conflict; use the F1 command index");
            return Some(UiAction::Continue);
        }
        Some(match self.invoke_extension_command(&matches[0]) {
            Ok(action) => action,
            Err(error) => {
                self.notice(error);
                UiAction::Continue
            }
        })
    }

    /// The loaded commands with this shortcut.
    fn shortcut_commands(&self, key: KeyEvent) -> Vec<String> {
        self.extensions
            .commands()
            .filter(|registered| {
                registered
                    .command
                    .shortcut
                    .as_deref()
                    .is_some_and(|shortcut| shortcut_matches(shortcut, key))
            })
            .map(|registered| registered.id())
            .collect()
    }

    pub(super) fn catalog_unavailable(&mut self, id: &str) -> Option<String> {
        if let Some(registered) = self.extensions.command(id) {
            if let Some(reason) =
                self.extension_command_abi_blocker(registered.manifest, registered.command)
            {
                return Some(reason.into());
            }
            let missing = self.extensions.missing_dependency(registered.manifest);
            let idle = self.editor.can_run_extension() && self.pending_nibble.is_none();
            let context = self.editor.extension_command_context(
                registered.manifest,
                registered.command,
                idle,
                true,
            );
            return registered
                .command
                .unavailable_reason(context)
                .map(str::to_owned)
                .or_else(|| {
                    missing.map(|service| format!("Load an extension that provides {service}"))
                });
        }
        self.builtin_unavailable(id)
    }

    fn builtin_unavailable(&self, id: &str) -> Option<String> {
        if let Ok(command) = resolve_command(id, &Map::new()) {
            match command {
                Command::ViewControl(control) => {
                    return self
                        .editor
                        .view_control_unavailable(control)
                        .map(str::to_owned);
                }
                Command::FindReferences
                | Command::NextReference
                | Command::OpenAssembly
                | Command::NopInstruction => {
                    // NextRf before an F6 search runs and shows HIEW's "No
                    // target" window, as its key does (FK-17).
                    return self
                        .editor
                        .analysis_command_unavailable(command)
                        .filter(|reason| *reason != hiewbie_core::NO_REFERENCE_SEARCH)
                        .map(str::to_owned);
                }
                _ => {}
            }
        }
        let editing = self.editor.is_editing();
        let current_view = self.editor.mode();
        let fixed_block = self
            .editor
            .block_selection()
            .is_some_and(|block| !block.is_marking);
        match id {
            // The editor argument is checked when the command runs.
            "edit.open-integer" | "edit.write-integer" | "edit.put-integer" => {
                self.integer_edit_unavailable(hiewbie_core::IntegerEditor::ByteBits)
            }
            // F3 asks about the earlier edit first.
            "edit.begin" if self.recovery_on_open => None,
            "edit.begin" if editing => Some("An edit transaction is already active"),
            "edit.write-character" if current_view != ViewMode::Text => {
                Some("Available in Text edit")
            }
            "edit.append-hex-byte" | "edit.write-hex-word" | "edit.restore-hex-word"
                if current_view != ViewMode::Hex || self.editor.is_inserting() =>
            {
                Some("Available in Hex overwrite")
            }
            "edit.append-hex-byte"
                if editing && self.editor.cursor().get() != self.editor.document().len() =>
            {
                Some("Select EOF in Hex overwrite")
            }
            "edit.toggle-insert" if current_view == ViewMode::Text && !editing => {
                Some("Begin Text editing before enabling insertion")
            }
            "edit.begin" | "edit.insert-fill" | "block.delete" | "block.copy" | "block.move"
            | "block.fill" | "block.import" | "repair.pe-checksum"
                if self.editor.is_read_only() =>
            {
                Some("The document is read-only")
            }
            "edit.write-byte"
            | "edit.append-hex-byte"
            | "edit.write-hex-word"
            | "edit.restore-hex-word"
            | "edit.write-character"
            | "edit.restore-byte"
            | "edit.restore-previous-byte"
            | "edit.undo"
            | "edit.redo"
            | "edit.delete-bytes"
            | "edit.truncate"
            | "edit.discard"
            | "file.save"
                if !editing =>
            {
                Some("Begin an edit transaction first")
            }
            "file.browse"
            | "file.history"
            | "file.next-recent"
            | "file.arguments"
            | "file.previous-argument"
            | "file.next-argument"
            | "file.reload"
            | "file.reread"
            | "file.close"
            | "block.export"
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
        .map(str::to_owned)
    }

    pub(super) fn command_index_key(
        &mut self,
        mut index: Box<CommandIndex>,
        key: KeyEvent,
    ) -> UiAction {
        let Some(key) = Help::route_key(&mut index.help, key) else {
            self.dialog = Some(Dialog::CommandIndex(index));
            return UiAction::Continue;
        };
        let previous_filter = index.filter.text();
        if index.history_key(key, &self.command_index_history) {
            if index.filter.text() != previous_filter {
                index.selected = 0;
            }
            self.dialog = Some(Dialog::CommandIndex(index));
            return UiAction::Continue;
        }
        let functions = index.functions(&self.extensions);
        if let Some(function) = modal_keys::action(&functions, key) {
            match function {
                Ok(IndexFunction::Help) => {
                    let topic = if index.arguments.is_some() {
                        HelpTopic::CommandArguments
                    } else {
                        HelpTopic::CommandFilter
                    };
                    index.help = Some(Help::new(topic).with_bindings(&functions));
                }
                Ok(IndexFunction::Steps) => {
                    index.error = None;
                    index.steps = !index.steps;
                }
                Err(reason) => index.error = Some(reason.into()),
            }
            self.dialog = Some(Dialog::CommandIndex(index));
            return UiAction::Continue;
        }
        index.error = None;
        if index.steps {
            // The steps only explain. Enter must not run what they show.
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter) || is_control_char(key, 'c') {
                index.steps = false;
            }
            self.dialog = Some(Dialog::CommandIndex(index));
            return UiAction::Continue;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if index.arguments.take().is_none() {
                self.dialog = Some(index.origin.restore());
                return UiAction::Continue;
            }
            index.argument_choices = History::default();
        } else {
            match (key.code, key.modifiers, index.arguments.is_none()) {
                (KeyCode::Up, KeyModifiers::NONE, true) => {
                    index.selected = index.selected.saturating_sub(1);
                }
                (KeyCode::Down, KeyModifiers::NONE, true) => {
                    let last = index.entries(&self.extensions).len().saturating_sub(1);
                    index.selected = (index.selected + 1).min(last);
                }
                (KeyCode::Enter, KeyModifiers::NONE, _) => {
                    if let Some(entry) =
                        index.entries(&self.extensions).get(index.selected).copied()
                    {
                        let id = entry.id();
                        let builtin = entry.built_in();
                        if let Some(reason) = self.catalog_unavailable(&id) {
                            index.error = Some(reason.to_owned());
                        } else if builtin.is_some_and(|info| !info.arguments.is_empty())
                            && index.arguments.is_none()
                        {
                            index.arguments = Some(TextField::command_arguments());
                            index.argument_choices = self.command_index_history.arguments_for(&id);
                        } else if builtin.is_none() {
                            index.remember(&mut self.command_index_history, &id);
                            match self.invoke_extension_command(&id) {
                                Ok(action) => return action,
                                Err(error) => index.error = Some(error),
                            }
                        } else {
                            let result = index.arguments().and_then(|arguments| {
                                let command = resolve_command(&id, &arguments)
                                    .map_err(|error| error.to_string())?;
                                self.run_index_command(command)
                            });
                            match result {
                                Ok(action) => {
                                    index.remember(&mut self.command_index_history, &id);
                                    return action;
                                }
                                Err(error) => index.error = Some(error),
                            }
                        }
                    }
                }
                _ => index.edit(key),
            }
        }
        if index.filter.text() != previous_filter {
            index.selected = 0;
        }
        self.dialog = Some(Dialog::CommandIndex(index));
        UiAction::Continue
    }

    fn run_index_command(&mut self, command: Command) -> Result<UiAction, String> {
        if self.pending_nibble.is_some()
            && (self.editor.is_inserting() || !matches!(command, Command::Save | Command::SaveCopy))
            && !matches!(
                command,
                Command::DiscardEdit
                    | Command::RestoreByte
                    | Command::RestoreFirstValue
                    | Command::RestorePreviousByte
                    | Command::OpenIntegerEdit(_)
                    | Command::WriteInteger { .. }
                    | Command::PutInteger { .. }
                    | Command::ExportScreen
                    | Command::OpenCalculator
                    | Command::ViewControl(ViewControl::Help | ViewControl::Insert)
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
                let verb = match command {
                    Command::InsertFill { .. } => "Insert",
                    _ => "Delete",
                };
                self.dialog = Some(Dialog::Resize(super::ResizeConfirmation {
                    command,
                    message: format!(
                        "{verb} {length:X}h bytes at {:X}h",
                        self.editor.cursor().get()
                    ),
                }));
                UiAction::Continue
            }
            _ => match self.dispatch_checked(command) {
                Err(hiewbie_core::Error::Unavailable(reason))
                    if command == Command::NextReference
                        && reason == hiewbie_core::NO_REFERENCE_SEARCH =>
                {
                    self.dialog = Some(Dialog::SearchNotice("No target"));
                    UiAction::Continue
                }
                result => result.map_err(|error| error.to_string())?,
            },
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
        let entries = index.entries(&self.extensions);
        let selected = entries.get(index.selected).copied();
        let window = ListWindow::new(area, text_width(area), DESCRIPTION_ROWS);
        let arguments = index
            .arguments
            .as_ref()
            .zip(selected.and_then(IndexEntry::built_in));
        // An argument error is in the window of the arguments.
        let error = index.error.as_deref().filter(|_| arguments.is_none());
        let state = match (error, selected) {
            (Some(error), _) => escaped_text(error),
            (None, None) => "No matching commands".to_owned(),
            (None, Some(entry)) => index.unavailable.get(&entry.id()).map_or_else(
                || format!("{}/{}", index.selected + 1, entries.len()),
                |reason| escaped_text(reason),
            ),
        };
        let (state, mut note) = window.state(["Commands".to_owned(), state]);
        let columns = window.columns(&[(1, "Name"), (KEY_COLUMN, "Key"), (ID_COLUMN, "ID")]);
        let surface = window.render(frame, columns, Line::from(state).centered());
        let body = surface.content;
        if body.is_empty() {
            return surface.close;
        }
        let line = row(body, 0);
        frame.render_widget(Paragraph::new("Filter").style(HEADER), line);
        if line.width > FILTER_COLUMN {
            let caret = index.filter.active_caret();
            render_edit_field(
                frame,
                Rect::new(
                    line.x + FILTER_COLUMN,
                    line.y,
                    line.width - FILTER_COLUMN,
                    1,
                ),
                &index.filter.text(),
                caret.filter(|_| !index.steps && index.arguments.is_none()),
                ACTIVE_SEARCH_FIELD,
                true,
            );
        }
        let rows = Rect {
            y: body.y + 1,
            height: body.height - 1,
            ..body
        };
        let first = first_row(index.selected, rows.height.into());
        for (visible, entry) in entries
            .iter()
            .copied()
            .skip(first)
            .take(rows.height.into())
            .enumerate()
        {
            let id = entry.id();
            let style = if first + visible == index.selected {
                FOCUSED_ROW
            } else if index.unavailable.contains_key(&id) {
                INACTIVE_ROW
            } else {
                ROW
            };
            let key = index.key_label(entry);
            let text = format!("{:<35} {key:<9} {id}", escaped_text(entry.name()));
            render_row(frame, rows, visible, &text, style);
        }
        if let Some(entry) = selected {
            note.push(format!(
                "{}: {}",
                entry.id(),
                escaped_text(entry.description())
            ));
        }
        let note = note.join(" | ");
        let child = if let Some((field, info)) = arguments {
            Some(index.render_arguments(frame, area, field, info))
        } else if index.steps
            && let Some(example) = index.example(&self.extensions)
        {
            Some(index.render_steps(frame, area, example))
        } else {
            None
        };
        // On a small terminal a window over the list can need these rows.
        if child
            .as_ref()
            .is_none_or(|child| child.content.bottom() + 2 + DESCRIPTION_ROWS < area.bottom())
        {
            window.note(frame, &note);
        }
        match &index.arguments {
            Some(field) => field.render_history(frame, area, &index.argument_choices),
            None => {
                index
                    .filter
                    .render_history(frame, area, &self.command_index_history.filters);
            }
        }
        child.map_or(surface.close, |child| child.close)
    }
}
