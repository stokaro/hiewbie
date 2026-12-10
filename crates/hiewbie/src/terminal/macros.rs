//! Native controls for semantic recordings. Playback stages edits only.

use std::io::Write;
use std::path::Path;

use hiewbie_core::{
    ByteSource, Command, CommandScript, MAX_SCRIPT_BYTES, ScriptPlayback, ScriptStep, ViewMode,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::field::TextField;
use super::modal_keys::{self, HELP_KEYS, HelpBinding};
use super::render::{FOCUSED_ROW, PANEL, dialog_surface_layout, render_edit_field, row};
use super::{
    Dialog, EntryColumn, FileAccess, Help, HelpTopic, Ui, UiAction, escaped_text, is_control_char,
};

const MANAGER_COMMANDS: [HelpBinding; 7] = [
    shortcut(
        'r',
        "Record / stop",
        "Start or stop recording editor commands",
    ),
    shortcut('p', "Play", "Play the loaded macro"),
    shortcut('i', "Inspect", "Inspect the loaded macro's steps"),
    shortcut('n', "Rename", "Rename the loaded macro"),
    shortcut('s', "Save new file", "Write the loaded macro to a new file"),
    shortcut('l', "Load file", "Load a portable macro file"),
    shortcut('d', "Clear loaded macro", "Clear the loaded macro"),
];

const STEP_COMMANDS: [HelpBinding; 3] = [
    shortcut('u', "Up", "Move the selected step up"),
    shortcut('d', "Down", "Move the selected step down"),
    shortcut('x', "Delete step", "Remove the selected step (also Delete)"),
];

const fn shortcut(key: char, label: &'static str, description: &'static str) -> HelpBinding {
    HelpBinding {
        key: KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE),
        label,
        description,
        available: true,
    }
}

fn with_availability(mut binding: HelpBinding, reason: Option<&'static str>) -> HelpBinding {
    if let Some(reason) = reason {
        binding.description = reason;
        binding.available = false;
    }
    binding
}

fn step_bindings(selected: usize, count: usize) -> [HelpBinding; 3] {
    let last = count.saturating_sub(1);
    STEP_COMMANDS.map(|binding| {
        let reason = match binding.key.code {
            KeyCode::Char('u') if selected == 0 => Some("This is the first step"),
            KeyCode::Char('d') if selected == last => Some("This is the last step"),
            KeyCode::Char('x') if count <= 1 => Some("Keep at least one step"),
            _ => None,
        };
        with_availability(binding, reason)
    })
}

fn shortcut_spans(
    bindings: impl IntoIterator<Item = HelpBinding>,
) -> impl Iterator<Item = Span<'static>> {
    bindings.into_iter().map(|binding| {
        let text = format!("{} {}   ", binding.key_label(), binding.label);
        let style = if binding.available {
            PANEL
        } else {
            PANEL.fg(Color::DarkGray)
        };
        Span::styled(text, style)
    })
}

pub(super) enum MacroPanel {
    Manage(Option<Help>),
    Input(Box<MacroPrompt>),
    Inspect { selected: usize, help: Option<Help> },
}

pub(super) struct MacroPrompt {
    purpose: MacroInput,
    field: TextField,
    error: Option<String>,
    help: Option<Help>,
}

#[derive(Clone, Copy)]
enum MacroInput {
    Load,
    Save,
    Rename,
}

impl MacroInput {
    fn prompt(self) -> &'static str {
        match self {
            Self::Load => "Load a recording from",
            Self::Save => "Save new recording as",
            Self::Rename => "Rename macro",
        }
    }
}

impl MacroPanel {
    pub(super) fn manage() -> Self {
        Self::Manage(None)
    }

    pub(super) fn help(&mut self) -> &mut Option<Help> {
        match self {
            Self::Manage(help) | Self::Inspect { help, .. } => help,
            Self::Input(input) => &mut input.help,
        }
    }

    fn help_topic(&self) -> HelpTopic {
        match self {
            Self::Manage(_) => HelpTopic::MacroManager,
            Self::Inspect { .. } => HelpTopic::MacroSteps,
            Self::Input(_) => HelpTopic::StringInput,
        }
    }

    fn input(purpose: MacroInput, field: TextField) -> Self {
        Self::Input(Box::new(MacroPrompt {
            purpose,
            field,
            error: None,
            help: None,
        }))
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        match self {
            Self::Input(input) if input.help.is_none() && !input.field.browsing_history() => {
                Some(input.field.limit())
            }
            _ => None,
        }
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if self.paste_limit().is_some()
            && let Self::Input(input) = self
        {
            input.error = input.field.paste(data).err().map(str::to_owned);
        }
    }
}

pub(super) struct Replay {
    playback: ScriptPlayback,
    startup: bool,
}

impl<S: ByteSource> Ui<S> {
    fn macro_manager_bindings(&self) -> [HelpBinding; 7] {
        let missing = self
            .recorded_macro
            .is_none()
            .then_some("No macro is loaded");
        let play = self.check_macro_play(self.recorded_macro.as_ref()).err();
        MANAGER_COMMANDS.map(|binding| {
            let reason = match binding.key.code {
                KeyCode::Char('r' | 'l') => None,
                KeyCode::Char('p') => play,
                _ => missing,
            };
            with_availability(binding, reason)
        })
    }

    pub(super) fn toggle_recording(&mut self) {
        if self.editor.is_recording() {
            match self.editor.finish_recording() {
                Ok(script) => {
                    self.notice(format!(
                        "Recorded {} commands | F1 - opens Macros",
                        script.commands.len()
                    ));
                    self.recorded_macro = Some(script);
                }
                Err(error) => self.notice(error),
            }
        } else if self.pending_nibble.is_some() || self.recovery_on_open {
            self.notice("Resolve the pending editor state before recording");
        } else {
            match self.editor.begin_recording() {
                Ok(()) => self.notice("Recording commands | Ctrl+. or F1 . stops"),
                Err(error) => self.notice(error),
            }
        }
    }

    pub(super) fn macro_key(&mut self, mut panel: MacroPanel, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(panel.help(), key) else {
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        };
        if let MacroPanel::Input(input) = &mut panel
            && input
                .field
                .history_key(key, &self.macro_histories[input.purpose as usize])
        {
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        }
        if modal_keys::action(HELP_KEYS, key).is_some() {
            let help = Help::new(panel.help_topic());
            let help = match &panel {
                MacroPanel::Manage(_) => help.with_extra_commands(self.macro_manager_bindings()),
                MacroPanel::Inspect { selected, .. } => help.with_extra_commands(step_bindings(
                    *selected,
                    self.recorded_macro
                        .as_ref()
                        .map_or(0, |script| script.commands.len()),
                )),
                MacroPanel::Input(_) => help,
            };
            *panel.help() = Some(help);
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if !matches!(panel, MacroPanel::Manage(_)) {
                self.dialog = Some(Dialog::Macro(MacroPanel::manage()));
            }
            return UiAction::Continue;
        }
        if matches!(panel, MacroPanel::Manage(_))
            && key.modifiers.is_empty()
            && let Some(binding) = self
                .macro_manager_bindings()
                .into_iter()
                .find(|binding| binding.key.code == key.code && !binding.available)
        {
            if key.code == KeyCode::Char('p') {
                self.notice(binding.description);
            }
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        }
        match &mut panel {
            MacroPanel::Manage(_) if key.modifiers.is_empty() => match key.code {
                KeyCode::Char('r') => {
                    self.toggle_recording();
                    return UiAction::Continue;
                }
                KeyCode::Char('p') => match self.start_macro_replay(None) {
                    Ok(()) => return UiAction::Continue,
                    Err(error) => self.notice(error),
                },
                KeyCode::Char('i') => {
                    panel = MacroPanel::Inspect {
                        selected: 0,
                        help: None,
                    };
                }
                KeyCode::Char('d') => {
                    self.recorded_macro = None;
                }
                KeyCode::Char('n') => {
                    if let Some(script) = &self.recorded_macro {
                        panel = MacroPanel::input(
                            MacroInput::Rename,
                            TextField::macro_name(script.name().unwrap_or_default()),
                        );
                    }
                }
                KeyCode::Char('l' | 's') => {
                    let purpose = if key.code == KeyCode::Char('s') {
                        MacroInput::Save
                    } else {
                        MacroInput::Load
                    };
                    panel = MacroPanel::input(purpose, TextField::path());
                }
                _ => {}
            },
            MacroPanel::Input(input) => {
                if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                    let value = input.field.text();
                    let result = match input.purpose {
                        MacroInput::Load => self.macro_file(false, &value),
                        MacroInput::Save => self.macro_file(true, &value),
                        MacroInput::Rename => self.recorded_macro.as_mut().map_or_else(
                            || Err("No macro is loaded".into()),
                            |script| script.rename(&value),
                        ),
                    };
                    match result {
                        Ok(()) => {
                            input
                                .field
                                .remember(&mut self.macro_histories[input.purpose as usize]);
                            panel = MacroPanel::manage();
                        }
                        Err(reason) => input.error = Some(reason),
                    }
                } else {
                    match input.field.edit(key) {
                        Ok(true) => input.error = None,
                        Ok(false) => {}
                        Err(reason) => input.error = Some(reason.to_owned()),
                    }
                }
            }
            MacroPanel::Inspect { selected, .. } if key.modifiers.is_empty() => {
                if let Some(script) = &mut self.recorded_macro {
                    let count = script.commands.len();
                    let last = count.saturating_sub(1);
                    let code = if key.code == KeyCode::Delete {
                        KeyCode::Char('x')
                    } else {
                        key.code
                    };
                    let allowed = !step_bindings(*selected, count)
                        .into_iter()
                        .any(|binding| binding.key.code == code && !binding.available);
                    match code {
                        KeyCode::Up => *selected = selected.saturating_sub(1),
                        KeyCode::Down => *selected = (*selected + 1).min(last),
                        KeyCode::Home => *selected = 0,
                        KeyCode::End => *selected = last,
                        KeyCode::Char('u') if allowed => {
                            script.commands.swap(*selected, *selected - 1);
                            *selected -= 1;
                        }
                        KeyCode::Char('d') if allowed => {
                            script.commands.swap(*selected, *selected + 1);
                            *selected += 1;
                        }
                        KeyCode::Char('x') if allowed => {
                            script.commands.remove(*selected);
                            *selected = (*selected).min(last - 1);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Macro(panel));
        UiAction::Continue
    }

    fn macro_file(&mut self, save: bool, path: &str) -> Result<(), String> {
        if path.is_empty() {
            return Err("Enter a recording file name".into());
        }
        let path = Path::new(path);
        if save {
            let script = self.recorded_macro.as_ref().ok_or("No recorded macro")?;
            let mut output =
                serde_json::to_vec_pretty(script).map_err(|error| error.to_string())?;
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
            self.notice("Saved a portable recording");
        } else {
            let script = crate::command_output::read_script(path)?;
            script.prepare()?;
            self.recorded_macro = Some(script);
            self.notice("Loaded a portable recording");
        }
        Ok(())
    }

    fn check_macro_play<'a>(
        &self,
        script: Option<&'a CommandScript>,
    ) -> Result<&'a CommandScript, &'static str> {
        if self.editor.is_recording() || self.editor.is_editing() || self.recovery_on_open {
            return Err("Finish the current recording, edit, or recovery first");
        }
        let script = script.ok_or("No macro is loaded")?;
        if script.read_only && !self.editor.is_read_only() {
            return Err("Open the input read-only to replay this recording");
        }
        Ok(script)
    }

    pub(super) fn start_macro_replay(
        &mut self,
        startup: Option<CommandScript>,
    ) -> Result<(), String> {
        let starting_up = startup.is_some();
        let script = self.check_macro_play(startup.as_ref().or(self.recorded_macro.as_ref()))?;
        let commands = script.prepare()?;
        if let Some(initial) = &script.initial {
            for command in initial.validate(&mut self.editor)? {
                self.dispatch_checked(command)
                    .map_err(|error| error.to_string())?;
            }
        }
        if let Some(script) = startup {
            self.recorded_macro = Some(script);
        }
        self.macro_replay = Some(Replay {
            playback: ScriptPlayback::new(commands),
            startup: starting_up,
        });
        self.notice("Replaying macro | Esc cancels");
        Ok(())
    }

    pub(super) fn cancel_macro(&mut self) {
        if let Some(replay) = self.macro_replay.take() {
            replay.playback.cancel(&mut self.editor);
            self.notice("Macro canceled; earlier edits remain pending");
        }
    }

    pub(super) fn advance_macro(&mut self) {
        let Some(mut replay) = self.macro_replay.take() else {
            return;
        };
        let was_editing = self.editor.is_editing();
        let result = self.replay_step(&mut replay.playback);
        if !was_editing && self.editor.is_editing() {
            self.file_access = FileAccess::Write;
            self.entry_column = if self.editor.mode() == ViewMode::Text {
                EntryColumn::Ascii
            } else {
                EntryColumn::Hex
            };
            self.edit_format = self.editor.executable().map(|image| image.format);
        }
        match result {
            Ok(true) => self.macro_replay = Some(replay),
            Ok(false) => self.notice(format!(
                "Replayed {} commands; source unchanged",
                replay.playback.executed()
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

    fn replay_step(&mut self, playback: &mut ScriptPlayback) -> Result<bool, String> {
        let command = match playback.step(&mut self.editor)? {
            ScriptStep::Advance(command) => command,
            ScriptStep::Pending => return Ok(true),
            ScriptStep::Finished => return Ok(false),
        };
        self.capture_navigation_viewport();
        let outcome = match command {
            Command::TransferBlock {
                transfer,
                placement,
            } => self.editor.start_block_transfer(transfer, placement),
            _ => self.dispatch_checked(command).map(|_| ()),
        };
        outcome.map_err(|error| playback.error(error))?;
        Ok(true)
    }

    pub(super) fn render_macros(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        panel: &MacroPanel,
    ) -> Rect {
        let surface = dialog_surface_layout(frame, area, 70, 15, " Macros ", PANEL);
        let body = surface.content;
        let status = || {
            if self.editor.is_recording() {
                "Recording accepted editor commands".to_owned()
            } else {
                self.recorded_macro.as_ref().map_or_else(
                    || "No macro loaded".into(),
                    |script| match script.name() {
                        Some(name) => format!(
                            "{} ({} commands)",
                            escaped_text(name),
                            script.commands.len()
                        ),
                        None => format!("{} commands ready", script.commands.len()),
                    },
                )
            }
        };
        match panel {
            MacroPanel::Manage(_) => {
                let [record, play, inspect, rename, save, load, clear] =
                    self.macro_manager_bindings();
                for (index, line) in [
                    Line::raw(status()),
                    Line::from_iter(shortcut_spans([record, play, inspect, rename])),
                    Line::from_iter(shortcut_spans([save, load, clear])),
                    Line::raw("F1 Help / Ctrl+G   Esc Close"),
                ]
                .into_iter()
                .enumerate()
                .take(usize::from(body.height))
                {
                    frame.render_widget(Paragraph::new(line).style(PANEL), row(body, index as u16));
                }
            }
            MacroPanel::Input(input) => {
                if body.height > 0 {
                    frame.render_widget(
                        Paragraph::new(input.purpose.prompt()).style(PANEL),
                        row(body, 0),
                    );
                }
                if body.height > 1 {
                    render_edit_field(
                        frame,
                        row(body, 1),
                        &input.field.text(),
                        input.field.active_caret().filter(|_| input.help.is_none()),
                        FOCUSED_ROW,
                        false,
                    );
                }
                if body.height > 2 {
                    let message = input
                        .error
                        .as_deref()
                        .unwrap_or("Enter Confirm   PgDn History   F1 Help / Ctrl+G   Esc Back");
                    frame.render_widget(
                        Paragraph::new(escaped_text(message)).style(PANEL),
                        row(body, 2),
                    );
                }
                input.field.render_history(
                    frame,
                    area,
                    &self.macro_histories[input.purpose as usize],
                );
            }
            MacroPanel::Inspect { selected, .. } => {
                if let Some(script) = &self.recorded_macro {
                    let rows = usize::from(body.height.saturating_sub(1));
                    let first = (selected + 1).saturating_sub(rows);
                    for (number, request) in
                        script.commands.iter().enumerate().skip(first).take(rows)
                    {
                        let args = serde_json::to_string(&request.arguments).unwrap_or_default();
                        let text = format!(
                            "{:>3} {} {}",
                            number + 1,
                            escaped_text(&request.id),
                            escaped_text(&args)
                        );
                        let style = if number == *selected {
                            FOCUSED_ROW
                        } else {
                            PANEL
                        };
                        frame.render_widget(
                            Paragraph::new(text).style(style),
                            row(body, (number - first) as u16),
                        );
                    }
                    if body.height > 0 {
                        let footer = if script.commands.len() > 1 {
                            let mut hints = vec![Span::raw("↑/↓ Select   ")];
                            hints.extend(shortcut_spans(step_bindings(
                                *selected,
                                script.commands.len(),
                            )));
                            hints.push(Span::raw("F1 Help   Esc Back"));
                            Line::from(hints)
                        } else {
                            Line::raw("F1 Help / Ctrl+G   Esc Back")
                        };
                        frame.render_widget(
                            Paragraph::new(footer).style(PANEL),
                            row(body, body.height - 1),
                        );
                    }
                }
            }
        }
        surface.close
    }
}
