//! Native controls for semantic recordings. Playback stages edits only.

use std::io::Write;
use std::path::Path;

use hiewbie_core::{
    ByteSource, Command, CommandScript, MAX_SCRIPT_BYTES, ScriptPlayback, ScriptStep, ViewMode,
};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;

use super::field::TextField;
use super::modal_keys::{self, HELP_KEYS};
use super::render::{FOCUSED_ROW, PANEL, dialog_surface_layout, render_edit_field, row};
use super::{
    Dialog, EntryColumn, FileAccess, Help, HelpTopic, Ui, UiAction, escaped_text, is_control_char,
};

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
            let topic = panel.help_topic();
            *panel.help() = Some(Help::new(topic));
            self.dialog = Some(Dialog::Macro(panel));
            return UiAction::Continue;
        }
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if !matches!(panel, MacroPanel::Manage(_)) {
                self.dialog = Some(Dialog::Macro(MacroPanel::manage()));
            }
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
                KeyCode::Char('i') if self.recorded_macro.is_some() => {
                    panel = MacroPanel::Inspect {
                        selected: 0,
                        help: None,
                    };
                }
                KeyCode::Char('d') if self.recorded_macro.is_some() => {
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
                    let save = key.code == KeyCode::Char('s');
                    if !save || self.recorded_macro.is_some() {
                        panel = MacroPanel::input(
                            if save {
                                MacroInput::Save
                            } else {
                                MacroInput::Load
                            },
                            TextField::path(),
                        );
                    }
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
                    let last = script.commands.len().saturating_sub(1);
                    match key.code {
                        KeyCode::Up => *selected = selected.saturating_sub(1),
                        KeyCode::Down => *selected = (*selected + 1).min(last),
                        KeyCode::Home => *selected = 0,
                        KeyCode::End => *selected = last,
                        KeyCode::Char('u') if *selected > 0 => {
                            script.commands.swap(*selected, *selected - 1);
                            *selected -= 1;
                        }
                        KeyCode::Char('d') if *selected < last => {
                            script.commands.swap(*selected, *selected + 1);
                            *selected += 1;
                        }
                        KeyCode::Delete | KeyCode::Char('x') if last > 0 => {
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

    pub(super) fn start_macro_replay(
        &mut self,
        startup: Option<CommandScript>,
    ) -> Result<(), String> {
        let starting_up = startup.is_some();
        if self.editor.is_recording() || self.editor.is_editing() || self.recovery_on_open {
            return Err("Finish the current recording, edit, or recovery first".into());
        }
        let script = startup
            .as_ref()
            .or(self.recorded_macro.as_ref())
            .ok_or("No macro is loaded")?;
        if script.read_only && !self.editor.is_read_only() {
            return Err("Open the input read-only to replay this recording".into());
        }
        let commands = script.prepare()?;
        if let Some(initial) = &script.initial {
            let (mode, offset) = initial.validate(&mut self.editor)?;
            for command in [Command::SetMode(mode), Command::Goto(offset)] {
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
                for (index, line) in [
                    status(),
                    "R Record / stop   P Play   I Inspect   N Rename".into(),
                    "S Save new file   L Load file   D Clear loaded macro".into(),
                    "F1 Help   Esc Close".into(),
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
                        .unwrap_or("Enter Confirm   PgDn History   F1 Help   Esc Back");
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
                        let keys = if script.commands.len() > 1 {
                            "↑/↓ Select   U/D Move   X Delete step   F1 Help   Esc Back"
                        } else {
                            "F1 Help   Esc Back"
                        };
                        frame.render_widget(
                            Paragraph::new(keys).style(PANEL),
                            row(body, body.height - 1),
                        );
                    }
                }
            }
        }
        surface.close
    }
}
