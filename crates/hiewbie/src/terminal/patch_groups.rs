//! Patch groups: pending changes with a name that can be switched on and off.
//! F5 in the list of pending changes opens them (#256).

use std::io::{self, Write};

use hiewbie::file::{FileSource, patch_groups as storage};
use hiewbie_core::listing::shorten_name;
use hiewbie_core::patch::{GroupState, PatchGroups};
use hiewbie_core::{ByteSource, Command};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::annotations::revision_work;
use super::field::TextField;
use super::help::{Help, HelpTopic};
use super::modal_keys::{self, Bar, Binding};
use super::render::{
    FOCUSED_ROW, HEADER, list_surface_layout, popup, render_plain_question, row,
    titled_file_prompt_surface,
};
use super::{Dialog, Ui, UiAction, escaped_text, is_control_char, save};
use crate::settings::cursor::CaretMode;

const WIDTH: u16 = 76;
const OTHER_FILE: &str = "The groups were made for other contents of this file. F7 takes this file";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Action {
    Help,
    Add,
    Name,
    Note,
    Chosen,
    Accept,
    Delete,
}

/// The groups of the open file.
#[derive(Default)]
pub(super) struct Visit {
    pub(super) groups: PatchGroups,
    stamp: storage::Stamp,
    /// The groups file was read, or there is none.
    pub(super) loaded: bool,
    /// The groups belong to other contents, so they cannot be switched.
    pub(super) foreign: bool,
    /// A save of the document changed the base of the groups file.
    pub(super) store_after_save: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Asking {
    NewName,
    Name,
    Note,
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) selected: usize,
    first: usize,
    prompt: Option<(Asking, TextField)>,
    /// F8 asked about the selected group.
    deleting: bool,
    pub(super) message: Option<String>,
    pub(super) help: Option<Help>,
}

impl Panel {
    fn functions(&self, visit: &Visit) -> Vec<Binding<Action>> {
        if self.help.is_some() || self.deleting {
            return Vec::new();
        }
        let help = Binding::help_key(Action::Help);
        if self.prompt.is_some() {
            return vec![help];
        }
        let none = visit.groups.groups().is_empty();
        let empty = "There are no groups yet; F2 makes one";
        let foreign = visit.foreign;
        vec![
            help,
            Binding::new(2, "Add", Action::Add)
                .documented("Make a group of the pending changes that are in no group")
                .disabled_if(foreign, OTHER_FILE),
            Binding::new(3, "Name", Action::Name)
                .documented("Change the name of the group")
                .disabled_if(none, empty),
            Binding::new(4, "Note", Action::Note)
                .documented("Describe the group")
                .disabled_if(none, empty),
            Binding::new(5, "Chosen", Action::Chosen)
                .documented("Switch every group as the groups file has it")
                .disabled_if(none || foreign, if none { empty } else { OTHER_FILE }),
            Binding::new(7, "Accept", Action::Accept)
                .documented("Use the groups with the contents that the file has now")
                .disabled_if(!foreign, "The groups belong to this file"),
            Binding::new(8, "Delete", Action::Delete)
                .documented("Forget the group. Its bytes stay in the edit")
                .disabled_if(none, empty),
        ]
    }

    pub(super) fn has_caret(&self) -> bool {
        self.help.is_none() && self.prompt.is_some()
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        self.prompt
            .as_ref()
            .map_or(CaretMode::Overwrite, |(_, field)| field.caret_mode())
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        self.prompt
            .as_ref()
            .filter(|_| self.help.is_none())
            .map(|(_, field)| field.limit())
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        if let Some((_, field)) = &mut self.prompt {
            self.message = field.paste(data).err().map(str::to_owned);
        }
    }

    fn ask(&mut self, asking: Asking, text: &str) {
        self.prompt = Some((asking, TextField::extension_argument(text)));
        self.message = None;
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn show_patch_groups(&mut self, message: Option<String>) {
        self.dialog = Some(Dialog::PatchGroups(Box::new(Panel {
            message: message.or_else(|| self.patch_groups.foreign.then(|| OTHER_FILE.into())),
            ..Panel::default()
        })));
    }

    pub(super) fn patch_groups_key(&mut self, mut panel: Box<Panel>, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut panel.help, key) else {
            self.dialog = Some(Dialog::PatchGroups(panel));
            return UiAction::Continue;
        };
        let mut stored = false;
        let escape = key.code == KeyCode::Esc || is_control_char(key, 'c');
        let functions = panel.functions(&self.patch_groups);
        if panel.deleting {
            if let Some(answer) = save::answer(key) {
                panel.deleting = false;
                if answer && let Some(group) = self.patch_groups.groups.remove(panel.selected) {
                    panel.message = Some(format!(
                        "{} is no group now. Its bytes stay as they are",
                        escaped_text(group.name())
                    ));
                    stored = true;
                }
            }
        } else if escape && panel.prompt.is_some() {
            panel.prompt = None;
            panel.message = None;
        } else if escape {
            self.open_patches();
            return UiAction::Continue;
        } else if let Some(result) = modal_keys::action(&functions, key) {
            match result {
                Ok(Action::Help) => {
                    let topic = if panel.prompt.is_some() {
                        HelpTopic::StringInput
                    } else {
                        HelpTopic::PatchGroups
                    };
                    panel.help = Some(Help::new(topic).with_bindings(&functions));
                }
                Ok(action) => stored = self.patch_groups_action(&mut panel, action),
                Err(reason) => panel.message = Some(reason.into()),
            }
        } else if let Some((asking, field)) = &mut panel.prompt {
            if (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::NONE) {
                let (asking, text) = (*asking, field.text());
                match self.accept_group_text(&mut panel, asking, &text) {
                    Ok(()) => {
                        panel.prompt = None;
                        stored = true;
                    }
                    Err(error) => panel.message = Some(error),
                }
            } else {
                panel.message = field.edit(key).err().map(str::to_owned);
            }
        } else if matches!(key.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) {
            let last = self.patch_groups.groups.groups().len().saturating_sub(1);
            match key.code {
                KeyCode::Up => panel.selected = panel.selected.saturating_sub(1),
                KeyCode::Down => panel.selected = (panel.selected + 1).min(last),
                KeyCode::Home | KeyCode::PageUp => panel.selected = 0,
                KeyCode::End | KeyCode::PageDown => panel.selected = last,
                KeyCode::Char(' ') => stored = self.switch_selected_group(&mut panel),
                KeyCode::Enter => {
                    if let Some(group) = self.patch_groups.groups.groups().get(panel.selected) {
                        let place = group.next(self.editor.cursor());
                        let name = escaped_text(group.name());
                        match self.dispatch_checked(Command::GotoFileTarget(place)) {
                            Ok(action) => {
                                self.top = place.get();
                                self.notice(format!(
                                    "{name} changes {:X} | Ctrl+U, F5 return to the groups",
                                    place.get()
                                ));
                                return action;
                            }
                            Err(error) => panel.message = Some(error.to_string()),
                        }
                    }
                }
                _ => {}
            }
        }
        let last = self.patch_groups.groups.groups().len().saturating_sub(1);
        panel.selected = panel.selected.min(last);
        self.dialog = Some(Dialog::PatchGroups(panel));
        if stored {
            UiAction::StorePatchGroups
        } else {
            UiAction::Continue
        }
    }

    /// Returns whether the groups file has to be written.
    fn patch_groups_action(&mut self, panel: &mut Panel, action: Action) -> bool {
        let selected = self.patch_groups.groups.groups().get(panel.selected);
        match action {
            Action::Help => {}
            Action::Add => {
                let free = self
                    .patch_groups
                    .groups
                    .ungrouped(self.editor.document_mut());
                match free {
                    Ok(changes) if changes.is_empty() => {
                        panel.message = Some(
                            "Every pending change is in a group. Edit first, and then press F2"
                                .into(),
                        );
                    }
                    Ok(_) => panel.ask(Asking::NewName, ""),
                    Err(error) => panel.message = Some(error.to_string()),
                }
            }
            Action::Name => {
                if let Some(group) = selected {
                    panel.ask(Asking::Name, group.name());
                }
            }
            Action::Note => {
                if let Some(group) = selected {
                    panel.ask(Asking::Note, group.note());
                }
            }
            Action::Chosen => self.switch_to_chosen_groups(panel),
            Action::Accept => return self.accept_group_base(panel),
            Action::Delete => panel.deleting = true,
        }
        false
    }

    fn accept_group_text(
        &mut self,
        panel: &mut Panel,
        asking: Asking,
        text: &str,
    ) -> Result<(), String> {
        let groups = &mut self.patch_groups.groups;
        let result = match asking {
            Asking::NewName => groups
                .ungrouped(self.editor.document_mut())
                .and_then(|changes| groups.add(text, changes))
                .map(|index| panel.selected = index),
            Asking::Name => groups.rename(panel.selected, text),
            Asking::Note => groups.set_note(panel.selected, text),
        };
        result.map_err(|error| escaped_text(&error.to_string()))?;
        panel.message = None;
        Ok(())
    }

    fn switch_selected_group(&mut self, panel: &mut Panel) -> bool {
        if self.patch_groups.foreign {
            panel.message = Some(OTHER_FILE.into());
            return false;
        }
        let Some(group) = self
            .patch_groups
            .groups
            .groups()
            .get(panel.selected)
            .cloned()
        else {
            return false;
        };
        let on = !matches!(group.state(self.editor.document_mut()), Ok(GroupState::On));
        match self.stage_edit(|editor| editor.switch_patch_group(&group, on).map(drop)) {
            Ok(()) => {
                self.clear_hex_entry();
                self.patch_groups.groups.set_enabled(panel.selected, on);
                panel.message = None;
                true
            }
            Err(error) => {
                panel.message = Some(escaped_text(&error));
                false
            }
        }
    }

    /// Switch all groups, or none of them when one cannot be switched.
    fn switch_to_chosen_groups(&mut self, panel: &mut Panel) {
        let groups = self.patch_groups.groups.groups().to_vec();
        let result = self.stage_edit(|editor| editor.choose_patch_groups(&groups).map(drop));
        self.clear_hex_entry();
        panel.message = Some(match result {
            Ok(()) => "The groups are as you left them. Ctrl+Z takes this back".into(),
            Err(error) => escaped_text(&error),
        });
    }

    fn accept_group_base(&mut self, panel: &mut Panel) -> bool {
        for group in self.patch_groups.groups.groups() {
            let problem = match group.state(self.editor.document_mut()) {
                Ok(GroupState::Mixed(place)) => format!(
                    "{} has other bytes at {:X}. F8 forgets the group",
                    escaped_text(group.name()),
                    place.get()
                ),
                Ok(_) => continue,
                Err(error) => error.to_string(),
            };
            panel.message = Some(problem);
            return false;
        }
        self.patch_groups.foreign = false;
        panel.message = Some("The groups belong to this file now".into());
        true
    }

    /// A save of the document can change bytes outside the groups.
    pub(super) fn patch_groups_saved_document(&mut self) {
        let visit = &mut self.patch_groups;
        visit.store_after_save =
            visit.loaded && !visit.foreign && !visit.groups.groups().is_empty();
    }

    pub(super) fn render_patch_groups(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        panel: &mut Panel,
    ) {
        let below_title = Rect::new(
            area.x,
            area.y.saturating_add(1),
            area.width,
            area.height.saturating_sub(1),
        );
        let surface = list_surface_layout(
            frame,
            area,
            popup(below_title, WIDTH, area.height.saturating_sub(4)),
            Line::from("═    Group                              Size    First at "),
            Line::from(" 'Space' = on or off ").centered(),
        );
        let body = surface.content;
        if body.height < 3 || body.width < 20 {
            return;
        }
        let groups = self.patch_groups.groups.groups().to_vec();
        let list = usize::from(body.height - 2);
        panel.first = panel.first.min(panel.selected);
        panel.first = panel.first.max(panel.selected.saturating_sub(list - 1));
        let name_width = usize::from(body.width).saturating_sub(36);
        for (line, (index, group)) in groups
            .iter()
            .enumerate()
            .skip(panel.first)
            .take(list)
            .enumerate()
        {
            let state = group.state(self.editor.document_mut());
            let mark = match state {
                Ok(GroupState::On) => 'x',
                Ok(GroupState::Off) => ' ',
                _ => '?',
            };
            // What F5 would change.
            let chosen = match state {
                Ok(GroupState::On) if !group.enabled => "chosen off",
                Ok(GroupState::Off) if group.enabled => "chosen on",
                Ok(GroupState::Mixed(_)) => "other bytes",
                _ => "",
            };
            let name = shorten_name(&escaped_text(group.name()), name_width).into_owned();
            let text = format!(
                "[{mark}] {name:name_width$} {:>6}    {:08X} {chosen}",
                count(group.bytes()),
                group.first().get()
            );
            let style = if index == panel.selected {
                FOCUSED_ROW
            } else {
                HEADER.fg(Color::Blue)
            };
            frame.render_widget(Paragraph::new(text).style(style), row(body, line as u16));
        }
        if groups.is_empty() {
            let text = "No groups. Edit the file, and F2 puts the changes into one";
            let style = HEADER.fg(Color::Blue);
            frame.render_widget(Paragraph::new(text).style(style), row(body, 0));
        }
        let note = groups
            .get(panel.selected)
            .map_or_else(String::new, |group| escaped_text(group.note()));
        let last = row(body, body.height - 1);
        let above = row(body, body.height - 2);
        frame.render_widget(Paragraph::new(note).style(HEADER), above);
        let message = panel.message.as_deref().unwrap_or_default();
        if let Some((asking, field)) = &panel.prompt {
            let title = match asking {
                Asking::NewName | Asking::Name => " Name of the group ",
                Asking::Note => " Note ",
            };
            let prompt = titled_file_prompt_surface(
                frame,
                area,
                70,
                Line::from(title).centered(),
                Line::from(message.to_owned()).centered(),
            );
            field.render(frame, row(prompt.content, 0), panel.help.is_none(), true);
        } else {
            frame.render_widget(Paragraph::new(message).style(HEADER), last);
        }
        let mut close = surface.close;
        if panel.deleting
            && let Some(group) = groups.get(panel.selected)
        {
            let question = format!("Forget the group {}", escaped_text(group.name()));
            close = render_plain_question(
                frame,
                area,
                &[&question, "Its bytes stay in the edit and in the file"],
            );
        }
        self.shortcut_pointer.frame(Rect::default(), 0, 0, close);
    }

    pub(super) fn render_patch_groups_bar(&self, frame: &mut Frame<'_>, area: Rect, panel: &Panel) {
        modal_keys::render(frame, area, &panel.functions(&self.patch_groups), Bar::Wide);
    }
}

fn count(bytes: usize) -> String {
    if bytes < 1000 {
        format!("{bytes} B")
    } else {
        format!("{}K", bytes.div_ceil(1024))
    }
}

/// Read the groups file the first time, and open the window.
pub(super) fn open(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut save::DeferredInputs,
) -> io::Result<()> {
    let mut message = None;
    if !ui.patch_groups.loaded {
        let source = ui.editor.document().source();
        let result = revision_work(terminal, guard, deferred, |canceled| {
            storage::load(source, canceled)
        })?;
        match result {
            Some(Ok(loaded)) => {
                ui.patch_groups.loaded = true;
                if let Some(loaded) = loaded {
                    ui.patch_groups.groups = loaded.groups;
                    ui.patch_groups.stamp = loaded.stamp;
                    ui.patch_groups.foreign = !loaded.matches;
                }
            }
            Some(Err(error)) => {
                ui.notice(format!("The groups file cannot be used: {error}"));
                return Ok(());
            }
            None => {
                ui.notice("The groups file was not read");
                return Ok(());
            }
        }
        if ui.patch_groups.groups.groups().is_empty() {
            message = Some("F2 puts the pending changes into a group".into());
        }
    }
    ui.show_patch_groups(message);
    Ok(())
}

/// Write the groups file. The window says when that fails, and keeps the groups.
pub(super) fn store(
    ui: &mut Ui<FileSource>,
    terminal: &mut ratatui::Terminal<super::EditorBackend<impl Write>>,
    guard: &mut super::TerminalGuard,
    deferred: &mut save::DeferredInputs,
) -> io::Result<()> {
    ui.patch_groups.store_after_save = false;
    let (source, visit) = (ui.editor.document().source(), &ui.patch_groups);
    let result = revision_work(terminal, guard, deferred, |canceled| {
        storage::save(source, &visit.stamp, &visit.groups, canceled)
    })?;
    let error = match result {
        Some(Ok(stamp)) => {
            ui.patch_groups.stamp = stamp;
            return Ok(());
        }
        Some(Err(error)) => error.to_string(),
        None => "canceled".into(),
    };
    let text = format!("The groups are not saved: {error}");
    match &mut ui.dialog {
        Some(Dialog::PatchGroups(panel)) => panel.message = Some(escaped_text(&text)),
        _ => ui.notice(text),
    }
    Ok(())
}
