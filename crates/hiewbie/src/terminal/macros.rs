//! HIEW 8.63's Ctrl+Minus list of nine macro slots and their playback.
//! Playback stages edits only.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use hiewbie_core::{
    ByteSource, Command, CommandScript, LastPass, MAX_SCRIPT_BYTES, MacroPasses, PlaybackOptions,
    PlaybackStart, ScriptPlayback, ScriptStep, ViewMode,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::field::TextField;
use super::list_window::{INACTIVE_ROW, ListWindow, first_row, render_row, row_style, text_width};
use super::macro_slots::SLOTS;
use super::modal_keys::{self, Bar, Binding, HELP_KEYS, HelpBinding};
use super::render::{
    ACTIVE_SEARCH_FIELD, ERROR_PANEL, FOCUSED_ROW, HEADER, PANEL, centered_cells,
    dialog_surface_layout, dialog_surface_with_bottom_title, dimmed_dialog_layout,
    render_edit_field, render_full_function_bar, row,
};
use super::{
    Dialog, EntryColumn, FileAccess, Help, HelpTopic, Ui, UiAction, escaped_text, is_control_char,
};
use crate::settings::cursor::CaretMode;

const STEP_COMMANDS: [HelpBinding; 3] = [
    shortcut('u', "Up", "Move the selected step up"),
    shortcut('d', "Down", "Move the selected step down"),
    shortcut('x', "Delete step", "Remove the selected step (also Delete)"),
];

/// The column header that HIEW 8.63 draws in the top border of the list.
const COLUMNS: &str = "═ # LS Keys  Delay(ms) Name ";
const EMPTY_SLOT: &str = "The slot is empty";

const fn shortcut(key: char, label: &'static str, description: &'static str) -> HelpBinding {
    HelpBinding {
        key: KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE),
        label,
        description,
        available: true,
    }
}

fn step_bindings(selected: usize, count: usize) -> [HelpBinding; 3] {
    let last = count.saturating_sub(1);
    STEP_COMMANDS.map(|mut binding| {
        let reason = match binding.key.code {
            KeyCode::Char('u') if selected == 0 => Some("This is the first step"),
            KeyCode::Char('d') if selected == last => Some("This is the last step"),
            KeyCode::Char('x') if count <= 1 => Some("Keep at least one step"),
            _ => None,
        };
        if let Some(reason) = reason {
            binding.description = reason;
            binding.available = false;
        }
        binding
    })
}

/// The step keys for the lower border, written as HIEW writes its own rare
/// keys there: `'*' = save to clipboard`.
fn step_key_line(selected: usize, count: usize) -> Line<'static> {
    let mut spans = Vec::new();
    for binding in step_bindings(selected, count) {
        spans.push(Span::raw(if spans.is_empty() { " " } else { ", " }));
        let style = if binding.available {
            HEADER
        } else {
            INACTIVE_ROW
        };
        let text = format!("'{}' = {}", binding.key_label(), binding.label);
        spans.push(Span::styled(text, style));
    }
    spans.push(Span::raw(" "));
    Line::from(spans).centered()
}

/// A Ctrl+digit chord that plays a slot. Ctrl+7 is a slot only where the
/// terminal reports it apart from Ctrl+/, the Help alias.
pub(super) fn slot_key(key: KeyEvent, control_digits_differ: bool) -> Option<usize> {
    match (key.code, key.modifiers) {
        (KeyCode::Char(digit @ ('0'..='6' | '8')), KeyModifiers::CONTROL) => {
            Some(usize::from(digit as u8 - b'0'))
        }
        // Legacy VT sends Ctrl+/ as the same byte, so there it stays Help.
        (KeyCode::Char('7'), KeyModifiers::CONTROL) if control_digits_differ => Some(7),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum ListCommand {
    Help,
    FromFirst,
    Apply,
    Delay,
    Rename,
    Unload,
    Store,
    Load,
    Up,
    Down,
    Loop,
    FailOnMiss,
}

/// How the program leaves once the slots are stored or dismissed.
#[derive(Clone, Copy)]
pub(super) enum Leave {
    Exit,
    KeepTimestamp,
}

impl Leave {
    fn action(self) -> UiAction {
        match self {
            Self::Exit => UiAction::Exit,
            Self::KeepTimestamp => UiAction::ExitKeepTimestamp,
        }
    }
}

pub(super) struct MacroPanel {
    selected: usize,
    /// Whether the slot list is open under the current window.
    list: bool,
    stage: Stage,
    help: Option<Help>,
}

enum Stage {
    List,
    Prompt(Box<MacroPrompt>),
    Question(Question),
    /// Enter on an empty slot.
    Empty,
    /// The commands of the selected slot. HIEW has no such view; I opens it.
    Steps(usize),
}

#[derive(Clone, Copy)]
enum Question {
    /// F8 on a slot with changes: store them first?
    Unload,
    /// Ctrl+. over a slot 0 with changes.
    Record,
    /// Leaving with a slot that has changes.
    Leave(Leave),
}

pub(super) struct MacroPrompt {
    purpose: MacroInput,
    field: TextField,
    error: Option<String>,
    after: AfterStore,
}

#[derive(Clone, Copy)]
enum AfterStore {
    List,
    Unload,
    Leave(Leave),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MacroInput {
    Delay,
    Rename,
    Store,
    Load,
}

impl MacroInput {
    /// Load, Store and Rename keep the histories of the former prompts.
    fn history(self) -> Option<usize> {
        match self {
            Self::Load => Some(0),
            Self::Store => Some(1),
            Self::Rename => Some(2),
            Self::Delay => None,
        }
    }

    fn is_file(self) -> bool {
        matches!(self, Self::Store | Self::Load)
    }
}

impl MacroPanel {
    pub(super) fn list() -> Self {
        Self {
            selected: 0,
            list: true,
            stage: Stage::List,
            help: None,
        }
    }

    fn question(selected: usize, question: Question) -> Self {
        Self {
            selected,
            list: false,
            stage: Stage::Question(question),
            help: None,
        }
    }

    pub(super) fn help(&mut self) -> &mut Option<Help> {
        &mut self.help
    }

    fn help_topic(&self) -> Option<HelpTopic> {
        match self.stage {
            Stage::List => Some(HelpTopic::MacroList),
            Stage::Steps(_) => Some(HelpTopic::MacroSteps),
            Stage::Prompt(_) => Some(HelpTopic::StringInput),
            Stage::Question(_) | Stage::Empty => None,
        }
    }

    fn prompt(&mut self, purpose: MacroInput, field: TextField, after: AfterStore) {
        self.stage = Stage::Prompt(Box::new(MacroPrompt {
            purpose,
            field,
            error: None,
            after,
        }));
    }

    /// Return to the list, or close the window that opened without it.
    fn back(mut self) -> Option<Self> {
        self.list.then(|| {
            self.stage = Stage::List;
            self
        })
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        match &self.stage {
            Stage::Prompt(input) => input.field.caret_mode(),
            _ => CaretMode::Overwrite,
        }
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        match &self.stage {
            Stage::Prompt(input)
                if self.help.is_none()
                    && input.error.is_none()
                    && !input.field.browsing_history() =>
            {
                Some(input.field.limit())
            }
            _ => None,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.paste_limit().is_some()
            && let Stage::Prompt(input) = &mut self.stage
        {
            input.error = input.field.paste(data).err().map(str::to_owned);
        }
    }

    /// The draft of a Store or Load prompt that F9 opens the browser with.
    pub(super) fn path_draft(&self) -> Option<String> {
        match &self.stage {
            Stage::Prompt(input) if input.purpose.is_file() => Some(input.field.text()),
            _ => None,
        }
    }

    pub(super) fn finish_path_choice(&mut self, path: Option<&Path>) {
        let (Some(path), Stage::Prompt(input)) = (path, &mut self.stage) else {
            return;
        };
        match path.to_str().map(TextField::prefilled_path) {
            Some(Ok(field)) => input.field = field,
            Some(Err(error)) => input.error = Some(error.into()),
            None => input.error = Some("Use a UTF-8 path".into()),
        }
    }
}

pub(super) struct Replay {
    playback: ScriptPlayback,
    startup: bool,
    /// A slot plays keys at the cursor. A recording with its own start repeats
    /// the recorded movements.
    at_cursor: bool,
    /// The slot that plays; a startup recording plays as slot 0.
    slot: usize,
    commands: Vec<Command>,
    options: PlaybackOptions,
    /// When the next command may run.
    due: Option<Instant>,
    /// Commands run in the passes before the current one.
    earlier: usize,
    /// F3 in the list plays the slot over a range.
    passes: Option<MacroPasses>,
}

impl Replay {
    /// HIEW 8.63 shows this digit in the title while the slot plays.
    pub(super) fn slot_digit(&self) -> char {
        u32::try_from(self.slot)
            .ok()
            .and_then(|slot| char::from_digit(slot, 10))
            .unwrap_or('?')
    }
}

enum Progress {
    Ran,
    Waiting,
    Done,
}

/// The layer of the list bar: HIEW 8.63 shows the Alt layer while Alt+Shift
/// is held.
fn list_layer(held: KeyModifiers) -> KeyModifiers {
    let held = held & (KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT);
    if held == KeyModifiers::ALT | KeyModifiers::SHIFT {
        KeyModifiers::ALT
    } else {
        held
    }
}

impl<S: ByteSource> Ui<S> {
    fn macro_list_bindings(&self, selected: usize) -> [Binding<ListCommand>; 12] {
        use ListCommand::*;

        let available = self.macros.availability(selected);
        let from_reason = if selected == 0 {
            "Slot 0 is the source"
        } else {
            "Slot 0 is empty"
        };
        [
            Binding::help_key(Help).documented("Show the keys of the macro list"),
            Binding::new(2, "From 0", FromFirst)
                .documented("Copy slot 0 into the selected slot")
                .disabled_if(!available.from_first, from_reason),
            Binding::new(3, "Apply", Apply)
                .documented(
                    "Play the slot over the block or from the cursor to the end of the file",
                )
                .disabled_if(!available.unload, EMPTY_SLOT),
            Binding::new(4, "Delay", Delay)
                .documented("Set the pause between two commands")
                .disabled_if(!available.delay, EMPTY_SLOT),
            Binding::new(5, "Rename", Rename).documented("Name the selected slot"),
            Binding::new(8, "Unload", Unload)
                .documented("Empty the selected slot")
                .disabled_if(!available.unload, EMPTY_SLOT),
            Binding::new(9, "Store", Store)
                .documented("Write the selected slot to a new file")
                .disabled_if(!available.store, EMPTY_SLOT),
            Binding::new(10, "Load", Load).documented("Read a macro file into the selected slot"),
            Binding::new(11, "Up", Up)
                .documented("Trade places with the slot above")
                .disabled_if(!available.up, "Slot 0 does not move"),
            Binding::new(12, "Down", Down)
                .documented("Trade places with the slot below")
                .disabled_if(!available.down, "Slot 0 and slot 8 do not move down"),
            Binding::new(1, "Loop", Loop)
                .modified(KeyModifiers::ALT)
                .documented("Play the slot again until Esc or an error")
                .disabled_if(!available.flags, EMPTY_SLOT),
            Binding::new(2, "FailSr", FailOnMiss)
                .modified(KeyModifiers::ALT)
                .documented("Stop playback when a search finds nothing")
                .disabled_if(!available.flags, EMPTY_SLOT),
        ]
    }

    pub(super) fn open_macro_list(&mut self) {
        self.dialog = Some(Dialog::Macro(MacroPanel::list()));
    }

    pub(super) fn toggle_recording(&mut self) {
        // A half-typed byte belongs to the commands before the key.
        if let Err(error) = self.commit_pending_overwrite() {
            self.notice(error.to_string());
            return;
        }
        if self.editor.is_recording() {
            match self.editor.finish_recording() {
                Ok(script) => {
                    self.notice(format!(
                        "Recorded {} commands | F1 - opens Macros",
                        script.commands.len()
                    ));
                    self.macros.record(script);
                }
                Err(error) => self.notice(error),
            }
        } else if self.pending_nibble.is_some() || self.recovery_on_open {
            self.notice("Finish the current byte or recovery before recording");
        } else if self.macros.get(0).changed && self.macros.get(0).is_loaded() {
            let mut panel = MacroPanel::question(0, Question::Record);
            if let Some(Dialog::Macro(list)) = self.dialog.take() {
                panel.list = list.list;
                panel.selected = list.selected;
            }
            self.dialog = Some(Dialog::Macro(panel));
        } else {
            self.begin_recording();
        }
    }

    fn begin_recording(&mut self) {
        match self.editor.begin_recording() {
            Ok(()) => self.notice("Recording commands | Ctrl+. or F1 . stops"),
            Err(error) => self.notice(error),
        }
    }

    /// Ask about each slot with changes before leaving, as HIEW does.
    pub(super) fn leave_with_macros(&mut self, leave: Leave) -> UiAction {
        match self.macros.first_unsaved() {
            Some(index) => {
                self.dialog = Some(Dialog::Macro(MacroPanel::question(
                    index,
                    Question::Leave(leave),
                )));
                UiAction::Continue
            }
            None => leave.action(),
        }
    }

    pub(super) fn macro_key(&mut self, mut panel: MacroPanel, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(panel.help(), key) else {
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        };
        if let Stage::Prompt(input) = &mut panel.stage {
            if input.error.is_some() {
                // Any key closes the error and returns to the draft.
                input.error = None;
                self.dialog = Some(Dialog::Macro(panel));
                return UiAction::Continue;
            }
            if let Some(history) = input.purpose.history()
                && input.field.history_key(key, &self.macro_histories[history])
            {
                self.dialog = Some(Dialog::Macro(panel));
                return UiAction::Continue;
            }
        }
        if let Some(topic) = panel.help_topic()
            && modal_keys::action(HELP_KEYS, key).is_some()
        {
            let help = Help::new(topic);
            let help = match panel.stage {
                Stage::List => help.with_bindings(&self.macro_list_bindings(panel.selected)),
                Stage::Steps(selected) => help.with_extra_commands(step_bindings(
                    selected,
                    self.macros.get(panel.selected).commands(),
                )),
                _ => help,
            };
            panel.help = Some(help);
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        }
        let stage = std::mem::replace(&mut panel.stage, Stage::List);
        match stage {
            Stage::List => self.macro_list_key(panel, key),
            Stage::Prompt(input) => self.macro_prompt_key(panel, *input, key),
            Stage::Question(question) => self.macro_question_key(panel, question, key),
            Stage::Empty => UiAction::Continue,
            Stage::Steps(selected) => {
                self.macro_steps_key(panel, selected, key);
                UiAction::Continue
            }
        }
    }

    fn macro_list_key(&mut self, mut panel: MacroPanel, mut key: KeyEvent) -> UiAction {
        let index = panel.selected;
        // A function key pressed while Alt+Shift is held runs the Alt layer
        // that the bar shows.
        if matches!(key.code, KeyCode::F(_)) && key.modifiers == self.held_modifiers {
            key.modifiers = list_layer(key.modifiers);
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            return UiAction::Continue;
        }
        if is_control_char(key, '.') {
            self.dialog = Some(Dialog::Macro(panel));
            self.toggle_recording();
            return UiAction::Continue;
        }
        if let Some(command) = modal_keys::action(&self.macro_list_bindings(index), key) {
            if matches!(command, Ok(ListCommand::Apply)) {
                if let Err(error) = self.apply_slot(index) {
                    self.notice(error);
                }
                return UiAction::Continue;
            }
            if let Ok(command) = command {
                self.macro_list_command(&mut panel, command);
            }
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        }
        if !key.modifiers.is_empty() {
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        }
        let last = SLOTS - 1;
        match key.code {
            KeyCode::Up => panel.selected = index.saturating_sub(1),
            KeyCode::Down => panel.selected = (index + 1).min(last),
            KeyCode::Home | KeyCode::PageUp => panel.selected = 0,
            KeyCode::End | KeyCode::PageDown => panel.selected = last,
            KeyCode::Enter => {
                if !self.macros.get(index).is_loaded() {
                    panel.list = false;
                    panel.stage = Stage::Empty;
                    self.dialog = Some(Dialog::Macro(panel));
                } else if let Err(error) = self.play_slot(index) {
                    self.notice(error);
                }
                return UiAction::Continue;
            }
            KeyCode::Char('i' | 'I') if self.macros.get(index).is_loaded() => {
                panel.stage = Stage::Steps(0);
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Macro(panel));
        UiAction::Continue
    }

    fn macro_list_command(&mut self, panel: &mut MacroPanel, command: ListCommand) {
        let index = panel.selected;
        match command {
            ListCommand::Help | ListCommand::Apply => {}
            ListCommand::FromFirst => {
                self.macros.copy_first(index);
            }
            ListCommand::Delay => panel.prompt(
                MacroInput::Delay,
                TextField::delay(self.macros.get(index).options.delay_ms),
                AfterStore::List,
            ),
            ListCommand::Rename => panel.prompt(
                MacroInput::Rename,
                TextField::macro_name(""),
                AfterStore::List,
            ),
            ListCommand::Unload if self.macros.get(index).changed => {
                panel.stage = Stage::Question(Question::Unload);
            }
            ListCommand::Unload => self.macros.unload(index),
            ListCommand::Store => {
                panel.prompt(MacroInput::Store, TextField::path(), AfterStore::List);
            }
            ListCommand::Load => {
                panel.prompt(MacroInput::Load, TextField::path(), AfterStore::List);
            }
            ListCommand::Up | ListCommand::Down => {
                if let Some(next) = self.macros.shift(index, matches!(command, ListCommand::Up)) {
                    panel.selected = next;
                }
            }
            ListCommand::Loop | ListCommand::FailOnMiss => {
                self.macros
                    .toggle(index, matches!(command, ListCommand::Loop));
            }
        }
    }

    fn macro_prompt_key(
        &mut self,
        mut panel: MacroPanel,
        mut input: MacroPrompt,
        key: KeyEvent,
    ) -> UiAction {
        let index = panel.selected;
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.dialog = panel.back().map(Dialog::Macro);
            return UiAction::Continue;
        }
        let browse = input.purpose.is_file()
            && (key.code, key.modifiers) == (KeyCode::F(9), KeyModifiers::NONE);
        if browse || (key.code, key.modifiers) != (KeyCode::Enter, KeyModifiers::NONE) {
            if !browse && let Err(reason) = input.field.edit(key) {
                input.error = Some(reason.to_owned());
            }
            panel.stage = Stage::Prompt(Box::new(input));
            self.dialog = Some(Dialog::Macro(panel));
            return if browse {
                UiAction::BrowseMacroFile
            } else {
                UiAction::Continue
            };
        }
        let value = input.field.text();
        let result = match input.purpose {
            MacroInput::Delay => {
                parse_delay(&value).map(|delay| self.macros.set_delay(index, delay))
            }
            MacroInput::Rename => {
                self.macros.rename(index, value.trim());
                Ok(())
            }
            MacroInput::Store => self.store_slot(index, &value),
            MacroInput::Load => self.load_slot(index, &value),
        };
        if let Err(reason) = result {
            input.error = Some(reason);
            panel.stage = Stage::Prompt(Box::new(input));
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        }
        if let Some(history) = input.purpose.history() {
            input.field.remember(&mut self.macro_histories[history]);
        }
        match input.after {
            AfterStore::List => {}
            AfterStore::Unload => self.macros.unload(index),
            AfterStore::Leave(leave) => return self.leave_with_macros(leave),
        }
        self.dialog = panel.back().map(Dialog::Macro);
        UiAction::Continue
    }

    fn macro_question_key(
        &mut self,
        mut panel: MacroPanel,
        question: Question,
        key: KeyEvent,
    ) -> UiAction {
        let index = panel.selected;
        let answer = match (key.code, key.modifiers) {
            (KeyCode::Char('y' | 'Y'), KeyModifiers::NONE | KeyModifiers::SHIFT) => Some(true),
            (KeyCode::Char('n' | 'N'), KeyModifiers::NONE | KeyModifiers::SHIFT) => Some(false),
            (KeyCode::Esc, _) => None,
            _ if is_control_char(key, 'c') => None,
            _ => {
                panel.stage = Stage::Question(question);
                self.dialog = Some(Dialog::Macro(panel));
                return UiAction::Continue;
            }
        };
        match (question, answer) {
            (_, None) | (Question::Record, Some(false)) => {
                self.dialog = panel.back().map(Dialog::Macro);
            }
            (Question::Unload, Some(true)) => {
                panel.prompt(MacroInput::Store, TextField::path(), AfterStore::Unload);
                self.dialog = Some(Dialog::Macro(panel));
            }
            (Question::Unload, Some(false)) => {
                self.macros.unload(index);
                self.dialog = panel.back().map(Dialog::Macro);
            }
            (Question::Record, Some(true)) => {
                self.dialog = panel.back().map(Dialog::Macro);
                self.begin_recording();
            }
            (Question::Leave(leave), Some(true)) => {
                panel.prompt(
                    MacroInput::Store,
                    TextField::path(),
                    AfterStore::Leave(leave),
                );
                self.dialog = Some(Dialog::Macro(panel));
            }
            (Question::Leave(leave), Some(false)) => {
                self.macros.keep_unsaved(index);
                return self.leave_with_macros(leave);
            }
        }
        UiAction::Continue
    }

    fn macro_steps_key(&mut self, mut panel: MacroPanel, mut selected: usize, key: KeyEvent) {
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            self.dialog = Some(Dialog::Macro(panel));
            return;
        }
        let count = self.macros.get(panel.selected).commands();
        let code = if key.code == KeyCode::Delete {
            KeyCode::Char('x')
        } else {
            key.code
        };
        let allowed = step_bindings(selected, count)
            .into_iter()
            .any(|binding| binding.key.code == code && binding.available);
        let last = count.saturating_sub(1);
        if key.modifiers.is_empty() {
            match code {
                KeyCode::Up => selected = selected.saturating_sub(1),
                KeyCode::Down => selected = (selected + 1).min(last),
                KeyCode::Home => selected = 0,
                KeyCode::End => selected = last,
                KeyCode::Char('u' | 'd' | 'x') if allowed => {
                    if let Some(script) = self.macros.script_mut(panel.selected) {
                        match code {
                            KeyCode::Char('u') => {
                                script.commands.swap(selected, selected - 1);
                                selected -= 1;
                            }
                            KeyCode::Char('d') => {
                                script.commands.swap(selected, selected + 1);
                                selected += 1;
                            }
                            _ => {
                                script.commands.remove(selected);
                                selected = selected.min(last - 1);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        panel.stage = Stage::Steps(selected);
        self.dialog = Some(Dialog::Macro(panel));
    }

    fn store_slot(&mut self, index: usize, path: &str) -> Result<(), String> {
        if path.is_empty() {
            return Err("Enter a macro file name".into());
        }
        let path = Path::new(path);
        let script = self
            .macros
            .get(index)
            .stored()
            .ok_or_else(|| EMPTY_SLOT.to_owned())?;
        let mut output = serde_json::to_vec_pretty(&script).map_err(|error| error.to_string())?;
        output.push(b'\n');
        if output.len() > MAX_SCRIPT_BYTES {
            return Err("Recording exceeds 512 KiB".into());
        }
        let parent = path.parent().filter(|dir| !dir.as_os_str().is_empty());
        let mut staged = tempfile::NamedTempFile::new_in(parent.unwrap_or(Path::new(".")))
            .map_err(|error| error.to_string())?;
        staged
            .write_all(&output)
            .map_err(|error| error.to_string())?;
        staged
            .as_file()
            .sync_all()
            .map_err(|error| error.to_string())?;
        staged
            .persist_noclobber(path)
            .map_err(|error| error.error.to_string())?;
        self.macros.stored_as(index, file_label(path));
        self.notice("Saved a portable recording");
        Ok(())
    }

    fn load_slot(&mut self, index: usize, path: &str) -> Result<(), String> {
        if path.is_empty() {
            return Err("Enter a macro file name".into());
        }
        let path = Path::new(path);
        let script = crate::command_output::read_script(path)?;
        script.prepare()?;
        self.macros.load(index, script, file_label(path));
        self.notice("Loaded a portable recording");
        Ok(())
    }

    fn check_macro_play<'a>(
        &self,
        script: Option<&'a CommandScript>,
    ) -> Result<&'a CommandScript, &'static str> {
        if self.editor.is_recording() || self.recovery_on_open {
            return Err("Finish the current recording or recovery first");
        }
        let script = script.ok_or("No macro is loaded")?;
        if script.read_only && !self.editor.is_read_only() {
            return Err("Open the input read-only to replay this recording");
        }
        Ok(script)
    }

    /// Play a startup recording once without a delay, then keep it in slot 0.
    /// Without one, play slot 0 with its columns.
    pub(super) fn start_macro_replay(
        &mut self,
        startup: Option<CommandScript>,
        start: PlaybackStart,
    ) -> Result<(), String> {
        let Some(script) = startup else {
            return self.play_slot(0);
        };
        self.begin_replay(&script, PlaybackOptions::default(), true, 0, start)?;
        let name = script.name().unwrap_or_default().to_owned();
        self.macros.load(0, script, name);
        Ok(())
    }

    /// Enter in the list and Ctrl+digit in the editor. HIEW 8.63 plays a
    /// slot at the cursor in the current mode (MAC-05).
    pub(super) fn play_slot(&mut self, index: usize) -> Result<(), String> {
        let slot = self.macros.get(index);
        let (script, options) = (slot.script.clone(), slot.options);
        let script = self.check_macro_play(script.as_ref())?;
        self.begin_replay(script, options, false, index, PlaybackStart::Current)
    }

    fn begin_replay(
        &mut self,
        script: &CommandScript,
        options: PlaybackOptions,
        startup: bool,
        slot: usize,
        start: PlaybackStart,
    ) -> Result<(), String> {
        self.check_macro_play(Some(script))?;
        let commands = script.prepare()?;
        self.commit_pending_overwrite()
            .map_err(|error| error.to_string())?;
        if self.pending_nibble.is_some() {
            // An inserted byte needs both digits.
            return Err("Finish the current byte before playing a macro".into());
        }
        for command in script.start_commands(&mut self.editor, start)? {
            self.dispatch_checked(command)
                .map_err(|error| error.to_string())?;
        }
        self.dialog = None;
        self.macro_replay = Some(Replay {
            playback: ScriptPlayback::new(commands.clone()),
            startup,
            at_cursor: start == PlaybackStart::Current,
            slot,
            commands,
            options,
            due: None,
            earlier: 0,
            passes: None,
        });
        self.notice("Replaying macro | Esc cancels");
        Ok(())
    }

    /// F3 in the list plays the slot again and again, without its delay, over the
    /// marked block or from the cursor to the end of the file. All passes are one
    /// step of Undo.
    pub(super) fn apply_slot(&mut self, index: usize) -> Result<(), String> {
        let script = self.macros.get(index).script.clone();
        let script = self.check_macro_play(script.as_ref())?;
        let options = PlaybackOptions {
            stop_on_search_miss: true,
            ..PlaybackOptions::default()
        };
        self.begin_replay(script, options, false, index, PlaybackStart::Current)?;
        match self.editor.begin_macro_passes() {
            Ok(passes) => {
                if let Some(replay) = &mut self.macro_replay {
                    replay.passes = Some(passes);
                }
                Ok(())
            }
            Err(error) => {
                self.macro_replay = None;
                Err(error.to_string())
            }
        }
    }

    pub(super) fn cancel_macro(&mut self) {
        if let Some(replay) = self.macro_replay.take() {
            replay.playback.cancel(&mut self.editor);
            match replay.passes {
                Some(passes) => self.end_passes(&passes, "You stopped it.", true),
                None => self.notice("Macro canceled; earlier edits remain pending"),
            }
        }
    }

    /// Say what the passes did, and why no other one follows. An incomplete pass
    /// is taken back.
    fn end_passes(&mut self, passes: &MacroPasses, reason: &str, incomplete: bool) {
        let length = self.editor.document().len();
        let mut reason = reason.to_owned();
        if incomplete && let Err(error) = self.editor.take_back_macro_pass(passes) {
            reason = error.to_string();
        }
        if self.editor.document().len() != length {
            self.reset_structural_view();
        }
        let times = match passes.passes() {
            0 => "Nothing applied.".to_owned(),
            1 => "Applied once".to_owned(),
            count => format!("Applied {count} times"),
        };
        let mut text = match (passes.passes(), passes.changes()) {
            (0, _) => times,
            (_, 0) => format!("{times} without a change."),
            (_, 1) => format!("{times}, 1 change."),
            (_, changes) => format!("{times}, {changes} changes."),
        };
        if passes.changes() > 0 && self.editor.macro_is_one_undo_step(passes) {
            text.push_str(" Ctrl+Z takes it back.");
        }
        if !reason.is_empty() {
            text.push(' ');
            text.push_str(&reason);
        }
        self.notice(text);
    }

    /// Start the next pass, or end the run.
    fn next_pass(&mut self, mut replay: Replay, mut passes: MacroPasses) {
        let length = self.editor.document().len();
        let reason = match self.editor.end_macro_pass(&mut passes) {
            Ok(None) => {
                self.notice(format!(
                    "Applying macro: {} times | Esc stops",
                    passes.passes()
                ));
                replay.playback = ScriptPlayback::new(replay.commands.clone());
                replay.passes = Some(passes);
                self.macro_replay = Some(replay);
                return;
            }
            Ok(Some(LastPass::End)) => String::new(),
            Ok(Some(LastPass::Stays)) if passes.passes() > 1 => String::new(),
            Ok(Some(LastPass::Stays)) => "The macro does not move forward.".into(),
            Ok(Some(LastPass::TooLong)) => "The rest is too short for one more.".into(),
            Ok(Some(LastPass::Full)) => "One edit holds no more changes.".into(),
            Err(error) => error.to_string(),
        };
        if self.editor.document().len() != length {
            self.reset_structural_view();
        }
        self.end_passes(&passes, &reason, false);
    }

    /// How long the run loop may wait before the next playback step.
    pub(super) fn macro_wait(&self, now: Instant) -> Option<Duration> {
        let replay = self.macro_replay.as_ref()?;
        Some(
            replay
                .due
                .map_or(Duration::ZERO, |due| due.saturating_duration_since(now)),
        )
    }

    pub(super) fn advance_macro(&mut self) {
        self.advance_macro_at(Instant::now());
    }

    pub(super) fn advance_macro_at(&mut self, now: Instant) {
        const SLICE: Duration = Duration::from_millis(16);
        loop {
            self.advance_macro_step(now);
            // The rows of the other views come from the frame on the screen.
            let applies = self
                .macro_replay
                .as_ref()
                .is_some_and(|replay| replay.passes.is_some());
            let needs_frame = self.editor.mode() != ViewMode::Hex || !self.editor.is_editing();
            if !applies || needs_frame || now.elapsed() >= SLICE {
                return;
            }
        }
    }

    pub(super) fn advance_macro_step(&mut self, now: Instant) {
        let Some(mut replay) = self.macro_replay.take() else {
            return;
        };
        if replay.due.is_some_and(|due| now < due) {
            self.macro_replay = Some(replay);
            return;
        }
        replay.due = None;
        let was_editing = self.editor.is_editing();
        let result = self.replay_step(&mut replay.playback, replay.at_cursor);
        if !was_editing && self.editor.is_editing() {
            self.file_access = FileAccess::Write;
            self.entry_column = if self.editor.mode() == ViewMode::Text {
                EntryColumn::Ascii
            } else {
                EntryColumn::Hex
            };
            self.edit_format = self.editor.executable().map(|image| image.format);
        }
        let missed = replay.playback.take_search_miss();
        if let Some(passes) = replay.passes.take() {
            match result {
                Ok(_) if missed => {
                    replay.playback.cancel(&mut self.editor);
                    self.end_passes(&passes, "A search found nothing.", true);
                }
                Ok(Progress::Ran | Progress::Waiting) => {
                    replay.passes = Some(passes);
                    self.macro_replay = Some(replay);
                }
                Ok(Progress::Done) => self.next_pass(replay, passes),
                Err(error) => {
                    replay.playback.cancel(&mut self.editor);
                    self.end_passes(&passes, &error, true);
                }
            }
            return;
        }
        match result {
            Ok(_) if missed && replay.options.stop_on_search_miss => {
                let executed = replay.earlier + replay.playback.executed();
                replay.playback.cancel(&mut self.editor);
                self.notice(format!(
                    "Macro stopped after {executed} commands: a search found nothing"
                ));
            }
            Ok(Progress::Ran) => {
                let delay = Duration::from_millis(replay.options.delay_ms.into());
                replay.due = (!delay.is_zero()).then(|| now + delay);
                self.macro_replay = Some(replay);
            }
            Ok(Progress::Waiting) => self.macro_replay = Some(replay),
            Ok(Progress::Done) if replay.options.repeat && !replay.commands.is_empty() => {
                // A loop starts again from the current position. The
                // recorded initial state applies to the first pass only.
                replay.earlier += replay.playback.executed();
                replay.playback = ScriptPlayback::new(replay.commands.clone());
                self.macro_replay = Some(replay);
            }
            Ok(Progress::Done) => self.notice(format!(
                "Replayed {} commands; source unchanged",
                replay.earlier + replay.playback.executed()
            )),
            Err(error) => {
                replay.playback.cancel(&mut self.editor);
                if replay.startup {
                    self.startup_macro_error = Some(error);
                } else {
                    self.notice(format!("{error}; earlier edits remain pending"));
                }
            }
        }
    }

    fn replay_step(
        &mut self,
        playback: &mut ScriptPlayback,
        at_cursor: bool,
    ) -> Result<Progress, String> {
        let command = match playback.step(&mut self.editor)? {
            ScriptStep::Advance(command) => command,
            ScriptStep::Pending => return Ok(Progress::Waiting),
            ScriptStep::Finished => return Ok(Progress::Done),
        };
        self.capture_navigation_viewport();
        let outcome = match command {
            Command::TransferBlock {
                transfer,
                placement,
            } => self.editor.start_block_transfer(transfer, placement),
            // A slot plays the keys. Rows from another place of the screen
            // would not turn the page here.
            Command::MoveOnScreen { key, .. } if at_cursor => self.row_key(key),
            _ => self.dispatch_checked(command).map(|_| ()),
        };
        outcome.map_err(|error| playback.error(error))?;
        Ok(Progress::Ran)
    }

    pub(super) fn render_macros(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        panel: &MacroPanel,
    ) -> Rect {
        let footer = row(area, area.height.saturating_sub(1));
        let mut close = Rect::default();
        if panel.list {
            close = self.render_macro_list(frame, area, panel.selected);
        }
        match &panel.stage {
            Stage::List => {
                let modifiers = list_layer(self.held_modifiers);
                modal_keys::render_named(
                    frame,
                    footer,
                    &self.macro_list_bindings(panel.selected),
                    &[],
                    Bar::Wide,
                    modifiers,
                );
            }
            Stage::Prompt(input) => {
                let mut labels = [""; 12];
                if input.purpose.is_file() {
                    labels[8] = "Files";
                }
                render_full_function_bar(frame, footer, &labels, &[]);
                close = self.render_macro_prompt(frame, area, input, panel.help.is_none());
                if let Some(error) = &input.error {
                    close = render_alert(frame, area, error);
                }
            }
            Stage::Question(question) => {
                render_full_function_bar(frame, footer, &[""; 12], &[]);
                let message = match question {
                    Question::Unload => {
                        format!("Store the changes to macro {}?", panel.selected)
                    }
                    // HIEW 8.63 quotes the slot name (MAC-08).
                    Question::Leave(_) => format!(
                        "Save macro #{} \"{}\" changes",
                        panel.selected,
                        escaped_text(&self.macros.get(panel.selected).name)
                    ),
                    Question::Record => "Macro 0 is not stored. Record over it?".to_owned(),
                };
                let body = dialog_surface_with_bottom_title(
                    frame,
                    area,
                    48,
                    5,
                    Line::from(" (Y)es or (N)o ? ").centered(),
                    ERROR_PANEL,
                );
                let y = body.y + body.height.saturating_sub(1) / 2;
                frame.render_widget(
                    Paragraph::new(message.as_str()).style(ERROR_PANEL),
                    centered_cells(area, body, &message, y),
                );
                close = Rect::default();
            }
            Stage::Empty => {
                render_full_function_bar(frame, footer, &[""; 12], &[]);
                close = render_alert(frame, area, &not_loaded(panel.selected));
            }
            Stage::Steps(selected) => {
                render_full_function_bar(frame, footer, &[""; 12], &[]);
                close = self.render_macro_steps(frame, area, panel.selected, *selected);
            }
        }
        close
    }

    fn render_macro_list(&self, frame: &mut Frame<'_>, area: Rect, selected: usize) -> Rect {
        let surface = dialog_surface_layout(frame, area, 63, 13, COLUMNS, HEADER);
        // One cell of the list background stays beside each border.
        let body = surface.content.inner(Margin::new(1, 0));
        for (index, slot) in self
            .macros
            .iter()
            .enumerate()
            .take(usize::from(body.height))
        {
            let options = slot.options;
            let text = format!(
                "{}{index} {}{}{:>5}{:>11} {}",
                if slot.changed { '*' } else { ' ' },
                if options.repeat { 'L' } else { '.' },
                if options.stop_on_search_miss {
                    'S'
                } else {
                    '.'
                },
                slot.commands(),
                options.delay_ms,
                escaped_text(&slot.name),
            );
            let style = if index == selected {
                FOCUSED_ROW
            } else {
                HEADER.fg(Color::Blue)
            };
            frame.render_widget(Paragraph::new(text).style(style), row(body, index as u16));
        }
        surface.close
    }

    fn render_macro_prompt(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        input: &MacroPrompt,
        active: bool,
    ) -> Rect {
        let (width, title) = match input.purpose {
            MacroInput::Delay => (38, ""),
            MacroInput::Rename => (40, " Macro name "),
            MacroInput::Store => (70, " Store macro to file: "),
            MacroInput::Load => (70, " Load macro from file: "),
        };
        let surface =
            dialog_surface_layout(frame, area, width, 5, Line::from(title).centered(), PANEL);
        let body = surface.content;
        if body.height == 0 || body.width < 20 {
            return surface.close;
        }
        let caret = input.field.active_caret().filter(|_| active);
        let field = if input.purpose == MacroInput::Delay {
            frame.render_widget(
                Paragraph::new("Delay ").style(PANEL),
                Rect::new(body.x + 1, body.y, 6, 1),
            );
            frame.render_widget(
                Paragraph::new(" milliseconds").style(PANEL),
                Rect::new(body.x + 18, body.y, body.width - 18, 1),
            );
            Rect::new(body.x + 7, body.y, 11, 1)
        } else {
            Rect::new(body.x + 1, body.y, body.width - 2, 1)
        };
        render_edit_field(
            frame,
            field,
            &input.field.text(),
            caret,
            ACTIVE_SEARCH_FIELD,
            true,
        );
        if input.purpose.is_file() {
            // The bottom border names the folder that relative paths use.
            let directory = std::env::current_dir()
                .map(|path| escaped_text(&path.display().to_string()))
                .unwrap_or_default();
            let directory = tail(&directory, usize::from(body.width));
            let width = directory.chars().count() as u16;
            frame.render_widget(
                Paragraph::new(directory).style(PANEL),
                Rect::new(body.x + (body.width - width) / 2, body.bottom(), width, 1),
            );
        }
        if let Some(history) = input.purpose.history() {
            input
                .field
                .render_history(frame, area, &self.macro_histories[history]);
        }
        surface.close
    }

    fn render_macro_steps(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        slot: usize,
        selected: usize,
    ) -> Rect {
        let title = format!(" Macro {slot} commands ");
        let Some(script) = &self.macros.get(slot).script else {
            return Rect::default();
        };
        let window = ListWindow::new(area, text_width(area), 1);
        let keys = if script.commands.len() > 1 {
            step_key_line(selected, script.commands.len())
        } else {
            Line::default()
        };
        // A narrow border has no room for the keys. They go under the list.
        let names_keys = keys.width() <= window.border();
        let note = if names_keys {
            String::new()
        } else {
            keys.to_string().trim().to_owned()
        };
        let surface = window.render(
            frame,
            Line::from(title).centered(),
            if names_keys { keys } else { Line::default() },
        );
        let body = surface.content;
        let rows = usize::from(body.height);
        let first = first_row(selected, rows);
        for (number, request) in script.commands.iter().enumerate().skip(first).take(rows) {
            let args = serde_json::to_string(&request.arguments).unwrap_or_default();
            let text = format!(
                "{:>3} {} {}",
                number + 1,
                escaped_text(&request.id),
                escaped_text(&args)
            );
            render_row(
                frame,
                body,
                number - first,
                &text,
                row_style(number == selected),
            );
        }
        window.note(frame, &note);
        surface.close
    }
}

fn parse_delay(value: &str) -> Result<u32, String> {
    if value.is_empty() {
        return Ok(0);
    }
    value
        .parse()
        .map_err(|_| format!("Enter at most {} milliseconds", u32::MAX))
}

/// The Name column after Store or Load: the file name without its folder.
fn file_label(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

/// The last `width` characters, so a long folder keeps its own name.
fn tail(text: &str, width: usize) -> &str {
    let count = text.chars().count();
    if count <= width {
        return text;
    }
    text.char_indices()
        .nth(count - width)
        .map_or("", |(at, _)| &text[at..])
}

/// HIEW 8.63 names an empty slot this way in the list and after Ctrl+N
/// (MAC-06, MAC-07).
fn not_loaded(slot: usize) -> String {
    format!("Macro {slot}: not loaded")
}

/// The window Ctrl+N opens over the view for an empty slot (MAC-06).
pub(super) fn render_not_loaded(frame: &mut Frame<'_>, area: Rect, slot: usize) {
    render_alert(frame, area, &not_loaded(slot));
}

/// HIEW's 48 by 5 error window, widened for a long message.
fn render_alert(frame: &mut Frame<'_>, area: Rect, message: &str) -> Rect {
    let message = escaped_text(message);
    let wanted = u16::try_from(message.chars().count().saturating_add(8)).unwrap_or(u16::MAX);
    let width = wanted.clamp(48, area.width.max(48));
    let surface = dimmed_dialog_layout(frame, area, width, 5, Line::default(), ERROR_PANEL);
    let body = surface.content;
    // HIEW 8.63 leaves the odd spare cell on the right (MAC-06, MAC-07).
    frame.render_widget(
        Paragraph::new(&*message).style(ERROR_PANEL),
        centered_cells(
            area,
            body,
            &message,
            body.y + body.height.saturating_sub(1) / 2,
        ),
    );
    surface.close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_keeps_the_end_of_long_folders() {
        assert_eq!(tail("abc", 5), "abc");
        assert_eq!(tail("/very/long/folder", 6), "folder");
        assert_eq!(tail("ab", 0), "");
    }

    #[test]
    fn delay_accepts_empty_and_rejects_overflow() {
        assert_eq!(parse_delay(""), Ok(0));
        assert_eq!(parse_delay("400"), Ok(400));
        assert!(parse_delay("99999999999").is_err());
    }

    #[test]
    fn ctrl_7_is_a_slot_only_where_it_differs_from_ctrl_slash() {
        let chord = |digit| KeyEvent::new(KeyCode::Char(digit), KeyModifiers::CONTROL);
        for differ in [false, true] {
            assert_eq!(slot_key(chord('0'), differ), Some(0));
            assert_eq!(slot_key(chord('8'), differ), Some(8));
            assert_eq!(slot_key(chord('9'), differ), None);
            assert_eq!(
                slot_key(
                    KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE),
                    differ
                ),
                None
            );
        }
        assert_eq!(slot_key(chord('7'), false), None);
        assert_eq!(slot_key(chord('7'), true), Some(7));
    }
}
