//! Native controls for semantic recordings. Playback stages edits only.

use std::io::Write;
use std::path::Path;
use std::vec::IntoIter;

use hiewbie_core::{ByteSource, Command, MAX_SCRIPT_BYTES, ViewMode};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;

use super::field::{Field, check_paste};
use super::render::{FOCUSED_ROW, PANEL, dialog_surface_layout, render_edit_field, row};
use super::{
    Dialog, EntryColumn, FileAccess, Ui, UiAction, escaped_text, is_control_char,
    unsafe_terminal_character,
};

const PATH_LIMIT: usize = 4096;
const BACKGROUND_LIMIT: usize = 256;
const SCAN_BYTES: usize = 64 * 1024;

pub(super) enum MacroPanel {
    Manage,
    Path {
        save: bool,
        field: Field<char>,
        error: Option<String>,
    },
    Inspect(usize),
}

impl MacroPanel {
    pub(super) fn paste_limit(&self) -> Option<usize> {
        matches!(self, Self::Path { .. }).then_some(PATH_LIMIT)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Self::Path { field, error, .. } = self {
            *error = data
                .and_then(|text| {
                    check_paste(text, PATH_LIMIT)?;
                    field.put_text(text, PATH_LIMIT)
                })
                .err()
                .map(str::to_owned);
        }
    }
}

pub(super) struct Replay {
    commands: IntoIter<Command>,
    executed: usize,
    background_left: usize,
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
        if key.code == KeyCode::Esc || is_control_char(key, 'c') {
            if !matches!(panel, MacroPanel::Manage) {
                self.dialog = Some(Dialog::Macro(MacroPanel::Manage));
            }
            return UiAction::Continue;
        }
        match &mut panel {
            MacroPanel::Manage if key.modifiers.is_empty() => match key.code {
                KeyCode::Char('r') => {
                    self.toggle_recording();
                    return UiAction::Continue;
                }
                KeyCode::Char('p') => match self.start_macro_replay() {
                    Ok(()) => return UiAction::Continue,
                    Err(error) => self.notice(error),
                },
                KeyCode::Char('i') if self.recorded_macro.is_some() => {
                    panel = MacroPanel::Inspect(0)
                }
                KeyCode::Char('d') if self.recorded_macro.is_some() => {
                    self.recorded_macro = None;
                }
                KeyCode::Char('l' | 's') => {
                    let save = key.code == KeyCode::Char('s');
                    if !save || self.recorded_macro.is_some() {
                        panel = MacroPanel::Path {
                            save,
                            field: Field::default(),
                            error: None,
                        };
                    }
                }
                _ => {}
            },
            MacroPanel::Path { save, field, error } => {
                *error = None;
                if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                    match self.macro_file(*save, &field.text()) {
                        Ok(()) => panel = MacroPanel::Manage,
                        Err(reason) => *error = Some(reason),
                    }
                } else if !field.edits(key)
                    && let KeyCode::Char(character) = key.code
                    && (key.modifiers - KeyModifiers::SHIFT).is_empty()
                    && !unsafe_terminal_character(character)
                {
                    *error = field
                        .type_char(character, PATH_LIMIT)
                        .err()
                        .map(str::to_owned);
                }
            }
            MacroPanel::Inspect(selected) if key.modifiers.is_empty() => {
                let last = self
                    .recorded_macro
                    .as_ref()
                    .map_or(0, |script| script.commands.len().saturating_sub(1));
                match key.code {
                    KeyCode::Up => *selected = selected.saturating_sub(1),
                    KeyCode::Down => *selected = (*selected + 1).min(last),
                    KeyCode::Home => *selected = 0,
                    KeyCode::End => *selected = last,
                    _ => {}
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

    fn start_macro_replay(&mut self) -> Result<(), String> {
        if self.editor.is_recording() || self.editor.is_editing() || self.recovery_on_open {
            return Err("Finish the current recording, edit, or recovery first".into());
        }
        let script = self.recorded_macro.as_ref().ok_or("No macro is loaded")?;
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
        self.macro_replay = Some(Replay {
            commands: commands.into_iter(),
            executed: 0,
            background_left: BACKGROUND_LIMIT,
        });
        self.notice("Replaying macro | Esc cancels");
        Ok(())
    }

    pub(super) fn cancel_macro(&mut self) {
        if self.macro_replay.take().is_some() {
            self.editor.cancel_search();
            self.editor.cancel_block_fill();
            self.editor.cancel_block_transfer();
            self.notice("Macro canceled; earlier edits remain pending");
        }
    }

    pub(super) fn advance_macro(&mut self) {
        let Some(mut replay) = self.macro_replay.take() else {
            return;
        };
        let was_editing = self.editor.is_editing();
        let result = self.replay_step(&mut replay);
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
                replay.executed
            )),
            Err(error) => {
                self.editor.cancel_search();
                self.editor.cancel_block_fill();
                self.editor.cancel_block_transfer();
                self.notice(format!("{error}; earlier edits remain pending"));
            }
        }
    }

    fn replay_step(&mut self, replay: &mut Replay) -> Result<bool, String> {
        if self.editor.is_searching()
            || self.editor.block_fill_position().is_some()
            || self.editor.block_transfer_position().is_some()
        {
            let Some(remaining) = replay.background_left.checked_sub(1) else {
                self.editor.cancel_search();
                self.editor.cancel_block_fill();
                self.editor.cancel_block_transfer();
                return Err("Macro background limit exceeded".into());
            };
            replay.background_left = remaining;
            if self.editor.is_searching() {
                self.editor
                    .step_search(SCAN_BYTES)
                    .map_err(|error| error.to_string())?;
            } else if self.editor.block_fill_position().is_some() {
                self.editor
                    .advance_block_fill()
                    .map_err(|error| error.to_string())?;
            } else {
                self.editor
                    .advance_block_transfer()
                    .map_err(|error| error.to_string())?;
            }
            return Ok(true);
        }
        let Some(command) = replay.commands.next() else {
            return Ok(false);
        };
        replay.executed += 1;
        self.capture_navigation_viewport();
        let outcome = match command {
            Command::TransferBlock {
                transfer,
                placement,
            } => self.editor.start_block_transfer(transfer, placement),
            _ => self.dispatch_checked(command).map(|_| ()),
        };
        outcome
            .map_err(|error| format!("Command {} ({}): {error}", replay.executed, command.id()))?;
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
                    |script| format!("{} commands ready", script.commands.len()),
                )
            }
        };
        match panel {
            MacroPanel::Manage => {
                for (index, line) in [
                    status(),
                    "R Record / stop   P Play   I Inspect".into(),
                    "S Save new file   L Load file   D Clear loaded macro".into(),
                    "Esc Close".into(),
                ]
                .into_iter()
                .enumerate()
                .take(usize::from(body.height))
                {
                    frame.render_widget(Paragraph::new(line).style(PANEL), row(body, index as u16));
                }
            }
            MacroPanel::Path { save, field, error } => {
                if body.height > 0 {
                    let title = if *save {
                        "Save new recording as"
                    } else {
                        "Load a recording from"
                    };
                    frame.render_widget(Paragraph::new(title).style(PANEL), row(body, 0));
                }
                if body.height > 1 {
                    render_edit_field(
                        frame,
                        row(body, 1),
                        &field.text(),
                        Some(field.caret()),
                        FOCUSED_ROW,
                        false,
                    );
                }
                if body.height > 2 {
                    let message = error.as_deref().unwrap_or("Enter Confirm   Esc Back");
                    frame.render_widget(
                        Paragraph::new(escaped_text(message)).style(PANEL),
                        row(body, 2),
                    );
                }
            }
            MacroPanel::Inspect(selected) => {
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
                        frame.render_widget(
                            Paragraph::new("↑/↓ Select   Esc Back").style(PANEL),
                            row(body, body.height - 1),
                        );
                    }
                }
            }
        }
        surface.close
    }
}
