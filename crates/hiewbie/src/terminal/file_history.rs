mod alternate;

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use hiewbie::file::{FileSource, PreviousBlockSource, multi_search::SourceStamp};
use hiewbie_core::{Command, FileNavigation, FileOffset, FileVisitState, ViewMode};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use unicode_segmentation::UnicodeSegmentation;

use crate::settings::{same_location, state};
use crate::startup::FileStartup;

use super::archive_open;
use super::help::{Help, HelpTopic};
use super::input::{HeldModifiers, InputEvent};
use super::modal_keys::{self, Bar, Binding};
use super::mouse::{ListGesture, ListPointer};
use super::render::{
    FOCUSED_ROW, HEADER, dialog_surface_layout, dialog_surface_with_tinted_shadow, history_surface,
    render_compact_alert, render_full_function_bar,
};
use super::restore_offer::{RESTORED_NOTICE, ReservedPath};
use super::text_encoding::EncodingSelection;
use super::text_view::TextViewport;
use super::{Dialog, EditorBackend};
use super::{
    TerminalGuard, Ui, escaped_native_name, escaped_text, is_control_char, ui_for_picked_file,
};

use state::MAX_RECENT;
const BODY: Style = HEADER.fg(Color::Blue);
const ERROR: Style = Style::new().fg(Color::LightYellow).bg(Color::Red);

#[derive(Debug)]
enum OpenError {
    Missing(String),
    /// The path is empty because an interrupted save reserved its original.
    Reserved(Box<ReservedPath>),
    Other(String),
}

impl OpenError {
    fn message(self) -> String {
        match self {
            Self::Missing(message) | Self::Other(message) => message,
            Self::Reserved(reserved) => reserved.kept(),
        }
    }
}

const EDITS_BLOCK_SWITCH: &str =
    "Save or discard the current edits before reopening or switching files";

/// Why the session cannot leave the current document now.
pub(super) fn switch_refusal(ui: &Ui<FileSource>) -> Option<&'static str> {
    (ui.editor.is_editing() || ui.editor.document().is_dirty()).then_some(EDITS_BLOCK_SWITCH)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Position {
    mode: ViewMode,
    offset: FileOffset,
    top: u64,
    at_eof: bool,
    hex_unaligned: bool,
    text_encoding: Option<EncodingSelection>,
    text_viewport: Option<TextViewport>,
}

impl Position {
    fn save(ui: &Ui<FileSource>) -> Self {
        Self {
            mode: ui.editor.mode(),
            offset: ui.editor.cursor(),
            top: ui.top,
            at_eof: ui.editor.cursor().get() == ui.editor.document().len(),
            hex_unaligned: ui.hex_unaligned,
            text_encoding: Some(ui.text.encoding.selection()),
            text_viewport: ui.text.viewport(),
        }
    }

    /// The mode and place that Files Ctrl+F9 carries to another file. A
    /// place past that file's end becomes its start.
    fn carried(ui: &Ui<FileSource>) -> Self {
        Self {
            at_eof: false,
            text_viewport: None,
            ..Self::save(ui)
        }
    }

    fn carry_to(mut self, ui: &mut Ui<FileSource>) {
        if self.offset.get() > ui.editor.document().len() {
            self.offset = FileOffset::new(0);
            self.top = 0;
        }
        self.restore(ui);
    }

    fn restore(self, ui: &mut Ui<FileSource>) {
        ui.dispatch(Command::SetMode(self.mode));
        let same_eof = self.at_eof && self.offset.get() == ui.editor.document().len();
        let position = match (self.mode, same_eof) {
            (ViewMode::Hex, true) => Command::GotoHexEof,
            (ViewMode::Text, true) => Command::GotoTextEof,
            _ => Command::Goto(self.offset),
        };
        ui.dispatch(position);
        ui.top = self.top.min(ui.editor.cursor().get());
        ui.hex_unaligned = self.mode == ViewMode::Hex && self.hex_unaligned;
        if let Some(encoding) = self.text_encoding {
            ui.text.encoding.select(encoding);
        }
        if let Some(viewport) = self.text_viewport {
            ui.restore_text_viewport(viewport);
        }
    }
}

#[derive(Debug)]
struct Visit {
    path: PathBuf,
    position: Position,
    resume: Option<Box<SavedVisit>>,
    marked: bool,
    startup_applied: bool,
    from_disk: bool,
    activation: u64,
}

#[derive(Debug)]
struct SavedVisit {
    source: SourceStamp,
    state: FileVisitState,
}

struct Argument {
    path: PathBuf,
    label: String,
}

impl Argument {
    fn new(path: &Path) -> Self {
        Self {
            path: std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()),
            label: escaped_native_name(path.as_os_str()),
        }
    }
}

/// Which file commands would reach another file. HIEW 8.63 grays FilArg,
/// PrvFil, NxtFil and Leave when they have nowhere to go (FK-06, FK-08).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FileChoices {
    /// A command-line file other than the current one exists.
    pub(super) other_argument: bool,
    /// Leave has an earlier visit to return to.
    pub(super) other_visit: bool,
}

/// The view in which a file opens. A visited file returns to its position in the
/// first two.
#[derive(Clone, Copy, Eq, PartialEq)]
enum View {
    /// The whole state of the last visit, for example its bookmarks and search.
    Visit,
    /// The file as it is on disk. An argument takes the options of the command
    /// line under the rules of [`FileSession::requires_argument_startup`].
    Reread,
    /// The mode, position and decoder of the command line.
    Options,
}

impl View {
    fn of(argument: Option<usize>) -> Self {
        match argument {
            Some(_) => Self::Reread,
            None => Self::Visit,
        }
    }
}

pub(super) struct FileSession {
    layout: crate::settings::Layout,
    spill: Option<SpillStorage>,
    recent: Vec<Visit>,
    arguments: Vec<Argument>,
    argument_index: Option<usize>,
    argument_width: u16,
    activation: u64,
    startup: FileStartup,
    read_only: bool,
    full_paths: bool,
    keep_state: bool,
    reuse_options: bool,
    archives: crate::settings::Archives,
    /// The state file that this session loaded, and the paths that were in the list
    /// of this copy then or at a save. Another running copy can write the same file.
    shared_state: Option<(PathBuf, BTreeSet<PathBuf>)>,
    /// An archive member that [`Self::read_member`] read for the next open.
    member: Option<(PathBuf, Result<FileSource, String>)>,
}

struct SpillStorage {
    directory: PathBuf,
    limits: hiewbie_core::SpillLimits,
    records: Records,
}

/// The private records that every document gets.
#[derive(Clone, Copy)]
pub(super) struct Records {
    /// Unsaved edits, for the next start after a crash.
    pub(super) drafts: bool,
    /// The bytes that saved edits replaced, for Undo.
    pub(super) originals: bool,
}

impl SpillStorage {
    fn attach(&self, ui: &mut Ui<FileSource>) -> io::Result<()> {
        let document = ui.editor.document_mut();
        if document.source().device_capabilities().is_none() {
            // Each document gets a private store, opened lazily on the first move.
            let store = hiewbie::file::SpillFile::new(self.directory.clone());
            document
                .attach_spill(Box::new(store), self.limits)
                .map_err(io::Error::other)?;
            self.attach_records(ui);
        }
        Ok(())
    }

    fn attach_records(&self, ui: &mut Ui<FileSource>) {
        // Both records find the file by its path, which a member of an archive
        // has not.
        if ui.editor.is_read_only() || ui.editor.document().source().is_member() {
            return;
        }
        if self.records.drafts {
            ui.pending_journal = Some(super::pending::Session::new(
                self.directory.with_file_name("pending"),
                ui.editor.document().source(),
            ));
        }
        if self.records.originals {
            ui.attach_originals(self.directory.with_file_name("undo"));
        }
    }
}

impl FileSession {
    pub(super) fn configure_spill(
        &mut self,
        ui: &mut Ui<FileSource>,
        directory: PathBuf,
        limits: hiewbie_core::SpillLimits,
        records: Records,
    ) -> io::Result<()> {
        let storage = SpillStorage {
            directory,
            limits,
            records,
        };
        storage.attach(ui)?;
        self.spill = Some(storage);
        Ok(())
    }

    /// Keep the private records from now on, once an earlier edit is settled.
    pub(super) fn attach_records(&self, ui: &mut Ui<FileSource>) {
        if let Some(storage) = &self.spill {
            storage.attach_records(ui);
        }
    }

    pub(super) fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub(super) fn new(
        ui: &Ui<FileSource>,
        first_argument: Option<&Path>,
        additional: Vec<PathBuf>,
        read_only: bool,
        startup: FileStartup,
    ) -> Self {
        let is_device = ui
            .editor
            .document()
            .source()
            .device_capabilities()
            .is_some();
        let first_argument = first_argument.filter(|_| !is_device);
        let arguments: Vec<_> = first_argument
            .into_iter()
            .chain(additional.iter().map(PathBuf::as_path))
            .map(Argument::new)
            .collect();
        let argument_width = arguments.iter().fold(12, |width, entry| {
            width.max(Line::raw(entry.label.as_str()).width())
        });
        Self {
            layout: ui.profile_layout,
            spill: None,
            recent: (!is_device)
                .then(|| Visit {
                    path: active_path(ui).to_path_buf(),
                    position: Position::save(ui),
                    resume: None,
                    marked: false,
                    startup_applied: first_argument.is_some(),
                    from_disk: false,
                    activation: 0,
                })
                .into_iter()
                .collect(),
            argument_index: (!is_device && !arguments.is_empty()).then_some(0),
            argument_width: u16::try_from(argument_width).unwrap_or(u16::MAX),
            arguments,
            activation: 0,
            startup,
            read_only,
            full_paths: true,
            keep_state: false,
            reuse_options: false,
            archives: crate::settings::Archives::default(),
            shared_state: None,
            member: None,
        }
    }

    pub(super) fn set_archives(&mut self, archives: crate::settings::Archives) {
        self.archives = archives;
    }

    /// What Files does with an archive.
    pub(super) const fn archives(&self) -> crate::settings::Archives {
        self.archives
    }

    /// Files Ctrl+F9: a file opened from Files or by Ctrl+F11 and Ctrl+F12
    /// starts in the mode and at the offset of the file it replaces. History
    /// keeps the place it recorded for each file.
    pub(super) fn set_keep_state(&mut self, keep: bool) {
        self.keep_state = keep;
    }

    /// Files Alt+F9: a file opened from Files starts as the command line says.
    pub(super) fn set_reuse_options(&mut self, reuse: bool) {
        self.reuse_options = reuse && self.has_options();
    }

    /// Whether the command line has options that Alt+F9 can reuse.
    pub(super) fn has_options(&self) -> bool {
        self.startup.has_options()
    }

    fn carry_state(&mut self, ui: &mut Ui<FileSource>, kept: Option<Position>, from: &Path) {
        if let Some(position) = kept
            && active_path(ui) != from
        {
            position.carry_to(ui);
            self.update(ui);
        }
    }

    pub(super) fn load_state(
        &mut self,
        ui: &mut Ui<FileSource>,
        path: &Path,
    ) -> Result<(), String> {
        self.check_state_location(ui, path)?;
        let saved = state::read(path)?;
        if saved.iter().any(|entry| same_location(path, &entry.path)) {
            return Err("The state file is also listed as an edited document".into());
        }
        let known = saved.iter().map(|entry| entry.path.clone()).collect();
        self.shared_state = Some((path.to_path_buf(), known));
        let current = active_path(ui).to_path_buf();
        self.activation = saved.len() as u64;
        if let Some(visit) = self.recent.first_mut() {
            visit.activation = self.activation;
        }
        for (index, entry) in saved.into_iter().enumerate() {
            let position = Position {
                mode: entry.mode.into(),
                offset: FileOffset::new(entry.offset),
                top: entry.top,
                at_eof: entry.at_eof,
                hex_unaligned: entry.hex_unaligned,
                text_encoding: None,
                text_viewport: None,
            };
            if entry.path == current {
                if let Some(visit) = self.recent.first_mut() {
                    visit.marked = entry.marked;
                    if self.startup.restore_from_state
                        && position.offset.get() <= ui.editor.document().len()
                    {
                        position.restore(ui);
                        visit.position = Position::save(ui);
                    }
                }
            } else if self.recent.len() < MAX_RECENT {
                self.recent.push(Visit {
                    path: entry.path,
                    position,
                    resume: None,
                    marked: entry.marked,
                    startup_applied: false,
                    from_disk: true,
                    activation: self.activation.saturating_sub(index as u64 + 1),
                });
            }
        }
        Ok(())
    }

    pub(super) fn save_state(&mut self, ui: &Ui<FileSource>, path: &Path) -> Result<(), String> {
        self.check_state_location(ui, path)?;
        self.update(ui);
        let own = self.recent.iter().map(|visit| {
            let entry = state::Visit {
                path: visit.path.clone(),
                mode: visit.position.mode.into(),
                offset: visit.position.offset.get(),
                top: visit.position.top,
                at_eof: visit.position.at_eof,
                hex_unaligned: visit.position.hex_unaligned,
                marked: visit.marked,
            };
            (entry, !visit.from_disk)
        });
        // A file that the user names for one checkpoint has the list of this copy.
        let shared = self.shared_state.as_ref().filter(|(file, _)| file == path);
        let entries = match shared {
            Some((_, known)) => state::merge(own.collect(), state::read(path)?, known),
            None => own.map(|(entry, _)| entry).collect(),
        };
        state::write(path, entries.into_iter())?;
        if let Some((file, known)) = &mut self.shared_state
            && file == path
        {
            known.extend(self.recent.iter().map(|visit| visit.path.clone()));
        }
        Ok(())
    }

    fn check_state_location(&self, ui: &Ui<FileSource>, path: &Path) -> Result<(), String> {
        if same_location(active_path(ui), path)
            || self
                .arguments
                .iter()
                .any(|file| same_location(&file.path, path))
            || self
                .recent
                .iter()
                .any(|visit| same_location(&visit.path, path))
        {
            return Err("Choose a state file distinct from the inspected documents".into());
        }
        Ok(())
    }

    pub(super) fn choices(&self, ui: &Ui<FileSource>) -> FileChoices {
        let current = active_path(ui);
        FileChoices {
            other_argument: self
                .arguments
                .iter()
                .any(|argument| argument.path != current),
            other_visit: self.recent.iter().any(|visit| visit.path != current),
        }
    }

    fn visit_index(&self, path: &Path) -> Option<usize> {
        self.recent.iter().position(|entry| entry.path == path)
    }

    fn update(&mut self, ui: &Ui<FileSource>) {
        if ui
            .editor
            .document()
            .source()
            .device_capabilities()
            .is_none()
            && let Some(index) = self.visit_index(active_path(ui))
        {
            self.recent[index].position = Position::save(ui);
        }
    }

    pub(super) fn search_paths(&self, scope: super::multi_search::Scope) -> Vec<PathBuf> {
        match scope {
            super::multi_search::Scope::Arguments => self
                .arguments
                .iter()
                .map(|file| file.path.clone())
                .collect(),
            super::multi_search::Scope::History => {
                self.recent.iter().map(|file| file.path.clone()).collect()
            }
            super::multi_search::Scope::Directory | super::multi_search::Scope::Current => {
                Vec::new()
            }
        }
    }

    pub(super) fn open_source(
        &mut self,
        ui: &mut Ui<FileSource>,
        source: FileSource,
    ) -> Result<(), String> {
        let from = active_path(ui).to_path_buf();
        let kept = self.keep_state.then(|| Position::carried(ui));
        let view = if self.reuse_options {
            View::Options
        } else {
            View::Reread
        };
        self.switch(ui, source, true, None, view)?;
        self.carry_state(ui, kept, &from);
        Ok(())
    }

    pub(super) fn refresh(&mut self, ui: &mut Ui<FileSource>, reread: bool) {
        // HIEW 8.63 keeps the held Ctrl or Alt layer on the bar after ReRead
        // and ReLoad until the key is released (FK-58).
        let held = ui.take_held_modifiers();
        self.reopen(ui, reread);
        ui.restore_held_modifiers(held);
    }

    fn reopen(&mut self, ui: &mut Ui<FileSource>, reread: bool) {
        let source = ui.editor.document().source();
        let path = source.path().to_path_buf();
        let reopened = if let Some(member) = self.take_member(&path) {
            member
        } else if reread {
            source.reread().map_err(|error| error.to_string())
        } else {
            FileSource::open(&path).map_err(|error| error.to_string())
        };
        let result = reopened
            .map_err(|error| format!("Refresh failed. {error}"))
            .and_then(|next| self.switch(ui, next, false, None, View::Reread));
        if let Err(error) = result {
            ui.notice(error);
            return;
        }
        // HIEW 8.63 shows its open alert again after ReLoad, over the view it
        // has cleared, and not after ReRead (HDR-08).
        if let Some(Dialog::OpenAlert { reload, .. }) = &mut ui.dialog {
            if reread {
                ui.dialog = None;
            } else {
                *reload = true;
            }
        }
    }

    /// The first file of the command line besides this one.
    pub(super) fn other_argument(&self, current: &Path) -> Option<PathBuf> {
        self.arguments
            .iter()
            .map(|argument| &argument.path)
            .find(|path| *path != current)
            .cloned()
    }

    pub(super) fn close(&mut self, ui: &mut Ui<FileSource>) {
        let current = active_path(ui).to_path_buf();
        let Some(previous) = self.last_other_visit(&current).map(Path::to_path_buf) else {
            return;
        };
        match self.open_path(ui, &previous, true, None) {
            Ok(()) => self.recent.retain(|visit| visit.path != current),
            Err(error) => ui.notice(error.message()),
        }
    }

    fn last_other_visit(&self, current: &Path) -> Option<&Path> {
        self.recent
            .iter()
            .filter(|visit| visit.path != current)
            .max_by_key(|visit| visit.activation)
            .map(|visit| visit.path.as_path())
    }

    /// The file that a navigation opens.
    fn destination(&self, ui: &Ui<FileSource>, navigation: FileNavigation) -> Option<&Path> {
        let current = active_path(ui);
        let argument = |next| {
            self.adjacent_argument(next)
                .map(|index| self.arguments[index].path.as_path())
        };
        match navigation {
            FileNavigation::NextRecent => self.next_recent(current),
            FileNavigation::PreviousArgument => argument(false),
            FileNavigation::NextArgument => argument(true),
            FileNavigation::Close => self.last_other_visit(current),
            FileNavigation::Reload | FileNavigation::Reread => self
                .visit_index(current)
                .map(|index| self.recent[index].path.as_path()),
            _ => None,
        }
    }

    /// Read the archive member that `navigation` opens. It can ask for a
    /// password, so it needs the terminal.
    pub(super) fn read_member(
        &mut self,
        terminal: &mut Terminal<EditorBackend<impl Write>>,
        guard: &mut TerminalGuard,
        ui: &mut Ui<FileSource>,
        navigation: FileNavigation,
    ) -> io::Result<()> {
        let Some(path) = self.destination(ui, navigation).map(Path::to_path_buf) else {
            return Ok(());
        };
        self.read_member_at(terminal, guard, ui, &path, |ui, _, frame| ui.render(frame))
    }

    fn read_member_at(
        &mut self,
        terminal: &mut Terminal<EditorBackend<impl Write>>,
        guard: &mut TerminalGuard,
        ui: &mut Ui<FileSource>,
        path: &Path,
        mut background: impl FnMut(&mut Ui<FileSource>, &Self, &mut Frame<'_>),
    ) -> io::Result<()> {
        self.member = None;
        // An open that the edits refuse asks for nothing.
        if switch_refusal(ui).is_some() {
            return Ok(());
        }
        let read = archive_open::member(terminal, guard, path, |frame| {
            background(ui, self, frame);
        })?;
        self.member = read.map(|source| (path.to_path_buf(), source));
        Ok(())
    }

    fn take_member(&mut self, path: &Path) -> Option<Result<FileSource, String>> {
        self.member
            .take()
            .filter(|(member, _)| member == path)
            .map(|(_, source)| source)
    }

    fn open_path(
        &mut self,
        ui: &mut Ui<FileSource>,
        path: &Path,
        promote: bool,
        argument: Option<usize>,
    ) -> Result<(), OpenError> {
        let name = escaped_native_name(path.file_name().unwrap_or(path.as_os_str()));
        let source = match self.take_member(path) {
            Some(member) => {
                member.map_err(|error| OpenError::Other(format!("Cannot open {name}. {error}")))?
            }
            None => FileSource::open(path).map_err(|error| {
                if let Some(reserved) = ReservedPath::after_open_error(path, &error) {
                    return OpenError::Reserved(Box::new(reserved));
                }
                let message = format!("Cannot open {name}. {error}");
                match error.kind() {
                    io::ErrorKind::NotFound => OpenError::Missing(message),
                    _ => OpenError::Other(message),
                }
            })?,
        };
        self.switch(ui, source, promote, argument, View::of(argument))
            .map_err(OpenError::Other)
    }

    fn requires_argument_startup(&self, previous: Option<usize>, argument: Option<usize>) -> bool {
        argument.is_some()
            && !(self.startup.restore_from_state
                && previous.is_some_and(|index| self.recent[index].from_disk))
            && (self.startup == FileStartup::default()
                || self.startup.repeat_defaults
                || self.startup.legacy_open
                || previous.is_none_or(|index| !self.recent[index].startup_applied))
    }

    fn select_path(
        &mut self,
        ui: &mut Ui<FileSource>,
        path: &Path,
        promote: bool,
        argument: Option<usize>,
    ) -> Result<(), OpenError> {
        if path == active_path(ui)
            && !self.requires_argument_startup(self.visit_index(path), argument)
        {
            if let Some(index) = argument {
                self.argument_index = Some(index);
            }
            return Ok(());
        }
        self.open_path(ui, path, promote, argument)
    }

    fn switch(
        &mut self,
        ui: &mut Ui<FileSource>,
        source: FileSource,
        promote: bool,
        argument: Option<usize>,
        view: View,
    ) -> Result<(), String> {
        if let Some(refusal) = switch_refusal(ui) {
            return Err(refusal.into());
        }
        let path = source.path().to_path_buf();
        let is_device = source.device_capabilities().is_some();
        let previous = self.visit_index(&path).filter(|_| !is_device);
        let startup_applied = previous.is_some_and(|index| self.recent[index].startup_applied);
        let apply_startup =
            view == View::Options || self.requires_argument_startup(previous, argument);
        let mut next = ui_for_picked_file(source, self.read_only);
        if let Some(storage) = &self.spill {
            storage
                .attach(&mut next)
                .map_err(|error| error.to_string())?;
        }
        ui.hand_over_extensions(&mut next);
        let result = if apply_startup {
            next.load_claiming_extensions();
            self.startup.apply_interactive(&mut next.editor)
        } else if startup_applied || argument.is_some() {
            self.startup.apply_interpretation(&mut next.editor)
        } else {
            next.editor
                .set_raw_decode_default(self.startup.raw_decode_default);
            let detected = next
                .editor
                .set_raw_detection(self.startup.raw_detection)
                .map_err(|error| error.to_string());
            if let Some(mode) = ui.profile_startup {
                next.dispatch(Command::SetMode(mode));
            }
            detected
        };
        if let Err(error) = result {
            next.hand_over_extensions(ui);
            return Err(format!(
                "Cannot open {}: {error}",
                escaped_native_name(path.as_os_str())
            ));
        }
        self.update(ui);
        let current_is_device = ui
            .editor
            .document()
            .source()
            .device_capabilities()
            .is_some();
        let switched_path = path != active_path(ui) || is_device != current_is_device;
        if switched_path {
            self.activation = self.activation.saturating_add(1);
            if !current_is_device {
                if let Some(index) = self.visit_index(active_path(ui)) {
                    self.recent[index].resume =
                        ui.editor.take_file_visit_state().and_then(|state| {
                            SourceStamp::capture(ui.editor.document().source())
                                .ok()
                                .map(|source| Box::new(SavedVisit { source, state }))
                        });
                }
                next.previous_block = ui
                    .editor
                    .block_selection()
                    .filter(|selection| !selection.is_marking)
                    .and_then(|selection| {
                        PreviousBlockSource::capture(ui.editor.document().source(), selection.range)
                            .ok()
                    });
            }
        } else {
            next.previous_block = ui.previous_block.take();
        }
        if let Some(index) = argument {
            self.argument_index = Some(index);
        } else if switched_path {
            self.argument_index = (!is_device)
                .then(|| {
                    self.arguments
                        .iter()
                        .position(|argument| argument.path == path)
                })
                .flatten();
        }
        next.editor.set_jump_table(ui.editor.jump_table());
        next.code_colors = ui.code_colors;
        next.theme = ui.theme;
        next.profile_layout = ui.profile_layout;
        next.hex_rows = ui.hex_rows;
        next.inspector_enabled = ui.inspector_enabled;
        next.later_keys = ui.later_keys;
        next.profile_text = ui.profile_text;
        next.profile_startup = ui.profile_startup;
        next.state_enabled = ui.state_enabled;
        next.state_file_name = ui.state_file_name.take();
        next.decoder_files = std::mem::take(&mut ui.decoder_files);
        next.aliases = std::mem::take(&mut ui.aliases);
        next.code_opcode_bytes = ui.code_opcode_bytes;
        next.symbolic_operands = ui.symbolic_operands;
        next.undecorated_exports = ui.undecorated_exports;
        next.ne_ordinals = std::mem::take(&mut ui.ne_ordinals);
        next.text.encoding.copy_tables_from(&ui.text.encoding);
        next.text.set_profile(next.profile_text);
        if apply_startup {
            next.apply_startup_viewport(&self.startup, ui.viewport_area);
            if let Some(problem) = self.startup.entry_problem(&next.editor) {
                next.notice(problem);
            }
        }
        next.prompt_histories = std::mem::take(&mut ui.prompt_histories);
        next.search_history = std::mem::take(&mut ui.search_history);
        next.screen_history = std::mem::take(&mut ui.screen_history);
        next.save_copy_history = std::mem::take(&mut ui.save_copy_history);
        next.block_read_histories = std::mem::take(&mut ui.block_read_histories);
        next.block_write_histories = std::mem::take(&mut ui.block_write_histories);
        next.patch_export_history = std::mem::take(&mut ui.patch_export_history);
        next.string_filter_history = std::mem::take(&mut ui.string_filter_history);
        next.extension_path_history = std::mem::take(&mut ui.extension_path_history);
        next.extension_output_history = std::mem::take(&mut ui.extension_output_history);
        next.macro_histories = std::mem::take(&mut ui.macro_histories);
        // HIEW 8.63 keeps the macro slots for the next file.
        next.macros = std::mem::take(&mut ui.macros);
        next.control_digits_differ = ui.control_digits_differ;
        next.alert_sound = ui.alert_sound;
        next.command_index_history = std::mem::take(&mut ui.command_index_history);
        next.extension_follower = ui.extension_follower.take();
        next.integer_value_histories = std::mem::take(&mut ui.integer_value_histories);
        next.assembly_history = std::mem::take(&mut ui.assembly_history);
        next.fill_assembly_history = std::mem::take(&mut ui.fill_assembly_history);
        next.fill_history = std::mem::take(&mut ui.fill_history);
        next.xor_assembly_history = std::mem::take(&mut ui.xor_assembly_history);
        next.xor_pattern = ui.xor_pattern;
        next.crypt = std::mem::take(&mut ui.crypt);
        next.calculator.take_history_from(&mut ui.calculator);
        if let Some(index) = previous {
            let visit = &mut self.recent[index];
            if apply_startup {
                visit.position = Position::save(&next);
                visit.startup_applied = true;
            } else if !visit.from_disk
                || visit.position.offset.get() <= next.editor.document().len()
            {
                visit.position.restore(&mut next);
            }
            if let Some(saved) = visit.resume.take()
                && view == View::Visit
                && switched_path
                && saved.source.check(next.editor.document().source()).is_ok()
            {
                next.editor.restore_file_visit_state(saved.state);
            }
            visit.from_disk = false;
            visit.activation = self.activation;
            if promote {
                let visit = self.recent.remove(index);
                self.recent.insert(0, visit);
            }
        } else if !is_device {
            self.recent.insert(
                0,
                Visit {
                    path,
                    position: Position::save(&next),
                    resume: None,
                    marked: false,
                    startup_applied: apply_startup,
                    from_disk: false,
                    activation: self.activation,
                },
            );
            self.recent.truncate(MAX_RECENT);
        }
        *ui = next;
        Ok(())
    }

    pub(super) fn advance(&mut self, ui: &mut Ui<FileSource>, navigation: FileNavigation) {
        let argument = match navigation {
            FileNavigation::PreviousArgument => self.adjacent_argument(false),
            FileNavigation::NextArgument => self.adjacent_argument(true),
            _ => None,
        };
        let Some(path) = self.destination(ui, navigation).map(Path::to_path_buf) else {
            return;
        };
        let from = active_path(ui).to_path_buf();
        let kept = (self.keep_state && argument.is_some()).then(|| Position::carried(ui));
        match self.select_path(
            ui,
            &path,
            navigation != FileNavigation::NextRecent,
            argument,
        ) {
            Ok(()) => self.carry_state(ui, kept, &from),
            Err(error) => ui.notice(error.message()),
        }
    }

    fn next_recent(&self, path: &Path) -> Option<&Path> {
        let from = self.visit_index(path).map_or(0, |index| index + 1);
        let marked_only = self.recent.iter().any(|visit| visit.marked);
        self.recent
            .iter()
            .cycle()
            .skip(from)
            .take(self.recent.len())
            .find(|entry| !marked_only || entry.marked)
            .map(|entry| entry.path.as_path())
    }

    fn adjacent_argument(&self, forward: bool) -> Option<usize> {
        let count = self.arguments.len();
        if count == 0 {
            return None;
        }
        let index = match (self.argument_index, forward) {
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => index.checked_sub(1).unwrap_or(count - 1),
            (None, true) => 0,
            (None, false) => count - 1,
        };
        Some(index)
    }

    fn row_count(&self, kind: ListKind) -> usize {
        if kind == ListKind::Recent {
            self.recent.len()
        } else {
            self.arguments.len()
        }
    }

    fn row_path(&self, kind: ListKind, index: usize) -> &Path {
        match kind {
            ListKind::Recent => &self.recent[index].path,
            ListKind::Arguments => &self.arguments[index].path,
        }
    }

    pub(super) fn pick(
        &mut self,
        terminal: &mut Terminal<EditorBackend<impl Write>>,
        guard: &mut TerminalGuard,
        ui: &mut Ui<FileSource>,
        kind: ListKind,
        held: &mut HeldModifiers,
    ) -> io::Result<Selection> {
        self.update(ui);
        let selected = match kind {
            ListKind::Recent => self.visit_index(active_path(ui)),
            ListKind::Arguments => self.argument_index,
        };
        let current = active_path(ui).to_path_buf();
        let mut dialog = List::new(kind, selected.unwrap_or(0));
        dialog.held = *held;
        loop {
            // Held Ctrl and Alt show the information panel over the list, as
            // HIEW 8.63 does in every state.
            let panel = super::license::holds_panel(dialog.held.get());
            guard.set_input_caret(
                dialog
                    .alternate
                    .as_ref()
                    .filter(|_| !panel && dialog.alternate_field_available())
                    .map(alternate::AlternateOpen::caret_mode),
            )?;
            guard.draw(terminal, |frame| {
                dialog.render_over(frame, ui, self, &current)
            })?;
            let action = loop {
                let event = guard.wait_for_input()?;
                if dialog.held.track(&event) {
                    break ListAction::Continue;
                }
                match event {
                    InputEvent::Terminal(Event::Key(key)) => {
                        let key = dialog.held.key(key);
                        break dialog.key(self, &current, key);
                    }
                    InputEvent::Terminal(Event::Paste(text))
                        if dialog.paste_alternate(Ok(&text)) =>
                    {
                        break ListAction::Continue;
                    }
                    #[cfg(windows)]
                    InputEvent::PasteRejected(error) if dialog.paste_alternate(Err(error)) => {
                        break ListAction::Continue;
                    }
                    InputEvent::Terminal(Event::Mouse(event)) if guard.mouse_enabled => {
                        if let Some(action) = dialog.mouse(self, &current, event, Instant::now()) {
                            break action;
                        }
                    }
                    InputEvent::Terminal(Event::Resize(_, _)) => {
                        dialog.pointer.reset();
                        break ListAction::Continue;
                    }
                    #[cfg(unix)]
                    InputEvent::Resumed => {
                        super::redraw_terminal(terminal)?;
                        dialog.pointer.reset();
                        break ListAction::Continue;
                    }
                    _ => {}
                }
            };
            *held = dialog.held;
            let (path, argument, alternate) = match action {
                ListAction::Continue => continue,
                ListAction::Close => return Ok(Selection::Close),
                ListAction::Files => return Ok(Selection::Files),
                ListAction::OpenAlternate(path) => (path, None, true),
                ListAction::Open(index) => (
                    self.row_path(kind, index).to_path_buf(),
                    (kind == ListKind::Arguments).then_some(index),
                    false,
                ),
            };
            self.read_member_at(terminal, guard, ui, &path, |ui, files, frame| {
                ui.render(frame);
                dialog.render(frame, files, &current);
            })?;
            let opened = self.open_listed(
                ui,
                &mut dialog,
                &path,
                argument,
                alternate,
                |files, ui, dialog, reserved| {
                    reserved.ask(terminal, guard, |frame| {
                        ui.render(frame);
                        dialog.render(frame, files, &current);
                    })
                },
            )?;
            if opened {
                return Ok(Selection::Close);
            }
        }
    }

    /// Open `path` chosen in the list. When History chooses a path that an
    /// interrupted save left empty, `ask` shows the Recovery offer over the
    /// list. `true` means the path is open and the list closes.
    fn open_listed(
        &mut self,
        ui: &mut Ui<FileSource>,
        dialog: &mut List,
        path: &Path,
        argument: Option<usize>,
        alternate: bool,
        ask: impl FnOnce(&Self, &mut Ui<FileSource>, &mut List, &ReservedPath) -> io::Result<bool>,
    ) -> io::Result<bool> {
        let opened = if alternate {
            self.open_path(ui, path, true, None)
        } else {
            self.select_path(ui, path, true, argument)
        };
        let reserved = match opened {
            Ok(()) => return Ok(true),
            Err(OpenError::Reserved(reserved)) if dialog.kind == ListKind::Recent => reserved,
            Err(error) => {
                dialog.report_open_error(error);
                return Ok(false);
            }
        };
        // Y would leave the current document, so refuse before moving
        // anything, as opening an existing file would.
        if let Some(refusal) = switch_refusal(ui) {
            dialog.error = Some(ListAlert::Message(refusal.into()));
            return Ok(false);
        }
        let accepted = ask(self, ui, dialog, &reserved)?;
        Ok(self.answer_offer(ui, dialog, &reserved, argument, accepted))
    }

    /// Declined, the list reports where the original is. Accepted, the
    /// original moves back and opens with the restore notice.
    fn answer_offer(
        &mut self,
        ui: &mut Ui<FileSource>,
        dialog: &mut List,
        reserved: &ReservedPath,
        argument: Option<usize>,
        accepted: bool,
    ) -> bool {
        if !accepted {
            dialog.error = Some(ListAlert::Message(reserved.kept()));
            return false;
        }
        let opened = reserved
            .restore()
            .and_then(|source| self.switch(ui, source, true, argument, View::of(argument)));
        match opened {
            Ok(()) => {
                ui.notice(RESTORED_NOTICE);
                true
            }
            Err(message) => {
                dialog.error = Some(ListAlert::Message(escaped_text(&message)));
                false
            }
        }
    }
}

fn active_path(ui: &Ui<FileSource>) -> &Path {
    ui.editor.document().source().path()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ListKind {
    Recent,
    Arguments,
}

pub(super) enum Selection {
    Close,
    Files,
}

enum ListAction {
    Continue,
    Close,
    Files,
    Open(usize),
    OpenAlternate(PathBuf),
}

enum ListAlert {
    MissingFile,
    Message(String),
}

#[derive(Clone, Copy)]
enum HistoryCommand {
    ShowHelp,
    Paths,
    AlternatePath,
    Mark,
    Delete,
    Files,
    MarkAll(bool),
    DeleteAll,
}

struct List {
    kind: ListKind,
    selected: usize,
    first: usize,
    page: usize,
    help: Option<Help>,
    alternate: Option<alternate::AlternateOpen>,
    error: Option<ListAlert>,
    pointer: ListPointer,
    held: HeldModifiers,
}

impl List {
    fn new(kind: ListKind, selected: usize) -> Self {
        Self {
            kind,
            selected,
            first: 0,
            page: 1,
            help: None,
            alternate: None,
            error: None,
            pointer: ListPointer::default(),
            held: HeldModifiers::default(),
        }
    }

    fn report_open_error(&mut self, error: OpenError) {
        self.error = Some(match error {
            OpenError::Missing(_) if self.kind == ListKind::Recent => ListAlert::MissingFile,
            _ => ListAlert::Message(escaped_text(&error.message())),
        });
    }

    fn alternate_field_available(&self) -> bool {
        self.error.is_none() && self.help.is_none()
    }

    fn paste_alternate(&mut self, data: Result<&str, &'static str>) -> bool {
        if self.alternate_field_available()
            && let Some(input) = &mut self.alternate
        {
            input.paste(data);
            return true;
        }
        false
    }

    fn bindings(&self, files: &FileSession, current: &Path) -> [Binding<HistoryCommand>; 9] {
        use HistoryCommand::*;
        let entry = files.recent.get(self.selected);
        [
            Binding::help_key(ShowHelp),
            Binding::new(2, "Path", Paths).documented("Toggle full file paths"),
            Binding::new(4, "AltPth", AlternatePath)
                .documented("Edit the selected path (Ctrl-Enter / Ctrl-J)")
                .disabled_if(entry.is_none(), "Select a file first"),
            Binding::new(5, "Mark", Mark)
                .documented("Toggle the selected file's mark")
                .disabled_if(entry.is_none(), "Select a file first"),
            Binding::new(8, "Delete", Delete)
                .documented("Remove the selected entry")
                .disabled_if(
                    entry.is_none_or(|entry| entry.path == current),
                    if entry.is_none() {
                        "Select a file first"
                    } else {
                        "The current file stays in History"
                    },
                ),
            Binding::new(9, "Files", Files).documented("Open the file browser"),
            Binding::new(5, "MrkAll", MarkAll(true))
                .modified(KeyModifiers::CONTROL)
                .documented("Mark every history entry"),
            Binding::new(5, "UnMark", MarkAll(false))
                .modified(KeyModifiers::ALT)
                .documented("Remove all marks"),
            Binding::new(8, "DelAll", DeleteAll)
                .modified(KeyModifiers::CONTROL)
                .documented("Delete every entry except the current file")
                .disabled_if(files.recent.len() <= 1, "History has no other files"),
        ]
    }

    fn key(&mut self, files: &mut FileSession, current: &Path, key: KeyEvent) -> ListAction {
        if key.kind == KeyEventKind::Release {
            return ListAction::Continue;
        }
        self.pointer.reset();
        if self.error.take().is_some() {
            return ListAction::Continue;
        }
        let Some(key) = Help::route_key(&mut self.help, key) else {
            return ListAction::Continue;
        };
        if let Some(input) = &mut self.alternate {
            if modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
                self.help = Some(Help::new(HelpTopic::HistoryAlternate));
                return ListAction::Continue;
            }
            return match input.key(key) {
                alternate::Action::Continue => ListAction::Continue,
                alternate::Action::Cancel => {
                    self.alternate = None;
                    ListAction::Continue
                }
                alternate::Action::Open(path) => ListAction::OpenAlternate(path),
            };
        }
        if is_control_char(key, 'c') || key.code == KeyCode::Esc && key.modifiers.is_empty() {
            if self.kind == ListKind::Arguments && files.row_count(self.kind) != 0 {
                files.argument_index = Some(self.selected);
            }
            return ListAction::Close;
        }
        // Windows VT can encode Ctrl+Enter as the same LF it sends for Ctrl+J.
        let command_key = if is_control_char(key, 'j')
            || (key.code, key.modifiers) == (KeyCode::Enter, KeyModifiers::CONTROL)
        {
            KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE)
        } else {
            key
        };
        if self.kind == ListKind::Recent
            && let Some(command) = modal_keys::action(&self.bindings(files, current), command_key)
        {
            use HistoryCommand::*;
            match command {
                Ok(ShowHelp) => {
                    self.help = Some(
                        Help::new(HelpTopic::HistoryFiles)
                            .with_bindings(&self.bindings(files, current)),
                    );
                }
                Ok(Paths) => files.full_paths = !files.full_paths,
                Ok(AlternatePath) => {
                    self.alternate = files
                        .recent
                        .get(self.selected)
                        .map(|entry| alternate::AlternateOpen::new(entry.path.clone()));
                }
                Ok(Mark) => {
                    let entry = &mut files.recent[self.selected];
                    entry.marked = !entry.marked;
                }
                Ok(Delete) => {
                    files.recent.remove(self.selected);
                    self.selected = self.selected.min(files.recent.len().saturating_sub(1));
                }
                // HIEW asks nothing and keeps the current file's mark.
                Ok(DeleteAll) => {
                    files.recent.retain(|entry| entry.path == current);
                    self.selected = 0;
                }
                Ok(Files) => return ListAction::Files,
                Ok(MarkAll(marked)) => files
                    .recent
                    .iter_mut()
                    .for_each(|entry| entry.marked = marked),
                Err(_) => {}
            }
            return ListAction::Continue;
        }
        if !key.modifiers.is_empty() {
            return ListAction::Continue;
        }
        let count = files.row_count(self.kind);
        let last = count.saturating_sub(1);
        match key.code {
            KeyCode::Enter if count > 0 => return ListAction::Open(self.selected),
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(self.page),
            KeyCode::PageDown => self.selected = (self.selected + self.page).min(last),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            _ => {}
        }
        ListAction::Continue
    }

    fn mouse(
        &mut self,
        files: &mut FileSession,
        current: &Path,
        event: MouseEvent,
        now: Instant,
    ) -> Option<ListAction> {
        if let Some(help) = &mut self.help {
            if help.mouse(event, now)? {
                self.help = None;
            }
            return Some(ListAction::Continue);
        }

        let key = match self.pointer.gesture(event, now)? {
            ListGesture::Select(row) => {
                self.selected = row;
                return Some(ListAction::Continue);
            }
            ListGesture::Activate(row) => {
                self.selected = row;
                KeyCode::Enter
            }
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Close => KeyCode::Esc,
        };
        Some(self.key(files, current, KeyEvent::new(key, KeyModifiers::NONE)))
    }

    /// The list over the document, with the information panel on top while
    /// Ctrl and Alt are held.
    fn render_over(
        &mut self,
        frame: &mut Frame<'_>,
        ui: &mut Ui<FileSource>,
        files: &FileSession,
        current: &Path,
    ) {
        ui.render(frame);
        self.render(frame, files, current);
        if super::license::holds_panel(self.held.get()) {
            ui.render_license_panel(frame, frame.area(), self.held.get());
        }
    }

    fn render(&mut self, frame: &mut Frame<'_>, files: &FileSession, current: &Path) {
        let area = frame.area();
        if area.is_empty() {
            self.pointer.frame(Rect::default(), 0, 0, Rect::default());
            return;
        }
        let centered = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        );
        let height = area.height.saturating_sub(4).max(5);
        let surface = if self.kind == ListKind::Recent {
            history_surface(
                frame,
                centered,
                area.width.saturating_sub(8).max(12),
                height,
                Line::raw("═ Mode  Offset "),
                HEADER,
            )
        } else {
            dialog_surface_with_tinted_shadow(
                frame,
                centered,
                files.argument_width.saturating_add(8),
                height,
                Line::default(),
                HEADER,
            )
        };
        let content = surface.content;
        self.page = usize::from(content.height).max(1);
        let count = files.row_count(self.kind);
        self.first = self
            .first
            .clamp(self.selected.saturating_sub(self.page - 1), self.selected)
            .min(count.saturating_sub(self.page));
        let rows = content.inner(Margin::new(1, 0));
        if self.help.is_none() && self.error.is_none() && self.alternate.is_none() {
            self.pointer.frame(rows, self.first, count, surface.close);
        }
        if !rows.is_empty() {
            for (relative, index) in (self.first..count).take(self.page).enumerate() {
                let line = Rect::new(rows.x, rows.y + relative as u16, rows.width, 1);
                let style = if self.selected == index {
                    FOCUSED_ROW
                } else {
                    BODY
                };
                frame.render_widget(Block::default().style(style), line);
                let row = if self.kind == ListKind::Recent {
                    fit_history_row(
                        history_row(&files.recent[index], files.full_paths),
                        usize::from(line.width),
                    )
                } else {
                    files.arguments[index].label.as_str().into()
                };
                frame.render_widget(Paragraph::new(row).style(style), line);
            }
        }
        if self.kind == ListKind::Arguments && !rows.is_empty() {
            let label = format!("{count} files");
            let width = u16::try_from(label.len())
                .unwrap_or(u16::MAX)
                .min(rows.width);
            frame.render_widget(
                Paragraph::new(label).style(HEADER),
                Rect::new(rows.x + (rows.width - width) / 2, rows.bottom(), width, 1),
            );
        }
        let bar = Rect::new(area.x, area.bottom() - 1, area.width, 1);
        if let Some(alert) = &self.error {
            render_full_function_bar(frame, bar, &[""; 12], &[]);
            let close = match alert {
                ListAlert::MissingFile => render_compact_alert(frame, area, "File not found"),
                ListAlert::Message(error) => {
                    let error_box =
                        dialog_surface_layout(frame, area, 66, 7, Line::default(), ERROR);
                    frame.render_widget(
                        Paragraph::new(error.as_str())
                            .wrap(Wrap { trim: true })
                            .style(ERROR),
                        error_box.content,
                    );
                    error_box.close
                }
            };
            self.pointer.frame(Rect::default(), 0, 0, close);
        } else if let Some(help) = &mut self.help {
            render_full_function_bar(frame, bar, &[""; 12], &[]);
            help.render(frame, area, files.layout);
        } else if let Some(input) = &self.alternate {
            modal_keys::render(frame, bar, modal_keys::HELP_KEYS, Bar::Wide);
            let close = input.render(frame, area);
            self.pointer.frame(Rect::default(), 0, 0, close);
        } else if self.kind == ListKind::Recent {
            let bindings = self.bindings(files, current);
            modal_keys::render_layer(frame, bar, &bindings, Bar::Wide, self.held.layer());
        } else {
            render_full_function_bar(frame, bar, &[""; 12], &[]);
        }
    }
}

/// HIEW 8.63 cuts a History row that does not fit and puts an arrow in its
/// last cell.
fn fit_history_row(row: String, width: usize) -> String {
    if width == 0 || Line::raw(row.as_str()).width() <= width {
        return row;
    }
    let mut fitted = String::with_capacity(row.len());
    let mut used = 0;
    for grapheme in row.graphemes(true) {
        let cells = Line::raw(grapheme).width();
        if used + cells >= width {
            break;
        }
        used += cells;
        fitted.push_str(grapheme);
    }
    fitted.push('→');
    fitted
}

fn history_row(entry: &Visit, full_path: bool) -> String {
    let path = if full_path {
        entry.path.as_os_str()
    } else {
        entry.path.file_name().unwrap_or(entry.path.as_os_str())
    };
    let path = escaped_native_name(path);
    let mode = match entry.position.mode {
        ViewMode::Text => "Text",
        ViewMode::Hex => "Hex ",
        ViewMode::Code => "Code",
    };
    let mark = if entry.marked { '•' } else { ' ' };
    format!("{mark}{mode}│{:08X}│{path}", entry.position.offset.get())
}

#[cfg(test)]
#[path = "file_history/tests.rs"]
mod tests;

#[cfg(all(test, unix))]
#[path = "file_history/restore_tests.rs"]
mod restore_tests;

#[cfg(test)]
pub(super) use tests::record_inventory;
