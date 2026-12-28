mod attributes;
mod device;
mod devices;
mod information;
mod roots;
mod shelf;
mod timestamp;

use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata};
use std::io::{self, Write};
use std::iter::Peekable;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use hiewbie::archive::{Opened, Opening, Purpose, Shelf};
use hiewbie::file::{DeviceOpenMode, FileSource};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::{Frame, Terminal};

pub(super) use timestamp::utc_time;

use super::EditorBackend;
use super::archive_open::{self, Followed};
use super::field::History;
use super::help::{Help, HelpTopic};
use super::input::{HeldModifiers, InputEvent};
use super::modal_keys::{self, Bar, Binding};
use super::mouse::{ListGesture, ListPointer};
use super::render::{BASE, FOCUSED_ROW, HEADER, dialog_surface_layout, render_full_function_bar};
use super::restore_offer::ReservedPath;
use super::symbol_info::SymbolInfo;
use super::wildcard_filter as filter;
use super::{TerminalGuard, Ui, escaped_native_name, escaped_text, is_control_char};
use super::{background, file_summary};
use crate::settings::cursor::CaretMode;
use filter::FilterInput;
pub(super) use information::FileInformation;

const MAX_ENTRIES: usize = 16_384;
/// HIEW keeps the size column ten cells wide.
const SIZE_WIDTH: u16 = 10;
const BODY: Style = HEADER.fg(Color::Blue);
const ERROR: Style = Style::new().fg(Color::LightYellow).bg(Color::Red);

/// How the session wants the list.
#[derive(Clone, Copy, Default)]
pub(super) struct Preferences {
    pub(super) layout: crate::settings::Layout,
    pub(super) read_only: bool,
    pub(super) archives: crate::settings::Archives,
    /// The command line has options for the first view of a file.
    pub(super) start_options: bool,
}

pub(super) fn browse(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    state: &mut Option<FilePicker>,
    preferences: Preferences,
    mut editor: Option<&mut Ui<FileSource>>,
    held: &mut HeldModifiers,
) -> io::Result<BrowseOutcome> {
    if state.is_none() {
        let current_file = editor
            .as_ref()
            .map(|ui| ui.editor.document().source().path());
        let directory = match std::env::current_dir() {
            Ok(directory) => directory,
            Err(error) => {
                if let Some(ui) = editor {
                    ui.notice(format!("Cannot read the working directory: {error}"));
                    return Ok(BrowseOutcome::Close);
                }
                return Err(error);
            }
        };
        *state = Some(FilePicker::new(directory, current_file));
    }
    let picker = state.as_mut().expect("the browser has been initialized");
    picker.history_available = editor.is_some();
    picker.read_only = preferences.read_only;
    picker.layout = preferences.layout;
    picker.archives = preferences.archives;
    picker.start_options = preferences.start_options;
    picker.held = *held;
    picker.reset_pointer();
    // An archive stays as it was read. Alt+F4 reads it again.
    if !picker.later_page && picker.shelf.is_none() {
        picker.reload();
    }
    loop {
        let action = picker.read_action(terminal, guard, editor.as_deref_mut());
        *held = picker.held;
        let action = action?;
        match action {
            Action::Continue => {}
            Action::Close => return Ok(BrowseOutcome::Close),
            Action::History => return Ok(BrowseOutcome::History),
            Action::UseDevice(source) => {
                return Ok(BrowseOutcome::Open {
                    source: Box::new(source),
                    restored: false,
                });
            }
            Action::Open(path) => {
                let opening = Opening::file(path, picker.purpose());
                let outcome =
                    picker.follow(terminal, guard, editor.as_deref_mut(), opening, None)?;
                if let Some(outcome) = outcome {
                    return Ok(outcome);
                }
            }
            Action::Follow { opening, selection } => {
                let outcome = picker.follow(
                    terminal,
                    guard,
                    editor.as_deref_mut(),
                    *opening,
                    selection.as_deref(),
                )?;
                if let Some(outcome) = outcome {
                    return Ok(outcome);
                }
            }
            Action::Describe(opening) => {
                picker.describe(terminal, guard, editor.as_deref_mut(), *opening)?;
            }
        }
    }
}

pub(super) enum BrowseOutcome {
    Close,
    History,
    Open {
        source: Box<FileSource>,
        /// The original that an interrupted save reserved was moved back.
        restored: bool,
    },
}

pub(super) fn browse_output(
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    editor: &mut Ui<FileSource>,
    draft: &Path,
) -> io::Result<Option<PathBuf>> {
    let working_directory = std::env::current_dir().unwrap_or_else(|_| {
        editor
            .editor
            .document()
            .source()
            .path()
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    });
    let hint = (!draft.as_os_str().is_empty()).then(|| working_directory.join(draft));
    let directory = hint
        .as_deref()
        .and_then(Path::parent)
        .filter(|parent| parent.is_dir())
        .unwrap_or(&working_directory);
    let mut picker = FilePicker::new(directory.to_owned(), hint.as_deref());
    picker.set_home(working_directory.clone());
    picker.output_selection = true;
    picker.layout = editor.profile_layout;
    picker.reload();
    loop {
        match picker.read_action(terminal, guard, Some(editor))? {
            Action::Open(path) => return Ok(Some(path)),
            Action::Close => return Ok(None),
            // The other keys are off while an output file is selected, which is never
            // in an archive.
            Action::Continue
            | Action::History
            | Action::UseDevice(_)
            | Action::Describe(_)
            | Action::Follow { .. } => {}
        }
    }
}

enum Action {
    Continue,
    History,
    Close,
    /// A file of the directory.
    Open(PathBuf),
    /// A path into an archive, and the row to select in its list.
    Follow {
        opening: Box<Opening>,
        selection: Option<OsString>,
    },
    UseDevice(FileSource),
    /// Say what a file is, without opening it in the editor.
    Describe(Box<Opening>),
}

#[derive(Clone, Copy)]
enum FileCommand {
    ShowHelp,
    Hidden,
    SortBy(Sort),
    Reverse,
    History,
    Filter,
    Reload,
    NextPage,
    Roots,
    Device,
    StorePath(usize),
    RecallPath(usize),
    KeepState,
    ReuseOptions,
    Home,
    SizeInUnits,
    /// Open the selected file for its members or for its bytes.
    OpenAs(Purpose),
    Information,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Name,
    Extension,
    Time,
    Size,
    DirectoryOrder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EntryKind {
    /// The `..` row.
    Up,
    Directory,
    File,
    /// An entry that the picker lists without opening as a file.
    Other,
}

struct Entry {
    name: OsString,
    kind: EntryKind,
    size: Option<u64>,
    display: String,
    screen_width: u16,
    marker: Option<char>,
    name_key: String,
    extension_key: String,
    modified: Option<SystemTime>,
    /// `modified` counts on the clock of the computer that made the archive.
    clock_time: bool,
    /// The attributes of a file, or the packed size in an archive.
    details: String,
    hidden: bool,
}

impl Entry {
    fn new(name: OsString, kind: EntryKind) -> Self {
        let display = escaped_native_name(&name);
        let screen_width = u16::try_from(Line::raw(display.as_str()).width()).unwrap_or(u16::MAX);
        let name_key = name.to_string_lossy().to_uppercase();
        let extension_key = name_key
            .rsplit_once('.')
            .map_or_else(String::new, |(_, extension)| extension.to_owned());
        Self {
            name,
            kind,
            size: None,
            display,
            screen_width,
            marker: None,
            name_key,
            extension_key,
            modified: None,
            clock_time: false,
            details: String::new(),
            hidden: false,
        }
    }

    /// The row that leaves the list. `heading` names the details column.
    fn up(heading: &str) -> Self {
        Self {
            details: heading.to_owned(),
            ..Self::new("..".into(), EntryKind::Up)
        }
    }

    fn native(name: OsString, metadata: &Metadata, target: Option<&Metadata>) -> Self {
        let hidden = attributes::is_hidden(&name, target.unwrap_or(metadata));
        let kind = match target {
            Some(target) if target.is_dir() => EntryKind::Directory,
            Some(target) if target.is_file() => EntryKind::File,
            _ => EntryKind::Other,
        };
        Self {
            size: target.filter(|target| target.is_file()).map(Metadata::len),
            modified: target.unwrap_or(metadata).modified().ok(),
            details: attributes::cells(metadata).iter().collect(),
            hidden,
            marker: attributes::name_marker(&name, metadata, target),
            ..Self::new(name, kind)
        }
    }

    fn prefix(&self, marks: bool, indent_files: bool) -> Option<char> {
        if marks {
            self.marker
                .or_else(|| (indent_files && !self.directory()).then_some(' '))
        } else {
            None
        }
    }

    fn directory(&self) -> bool {
        matches!(self.kind, EntryKind::Up | EntryKind::Directory)
    }
}

/// The entries that the list has not read yet.
enum Remaining {
    Directory(Box<Peekable<fs::ReadDir>>),
    Archive(Peekable<std::vec::IntoIter<hiewbie::archive::Row>>),
}

impl Remaining {
    fn more(&mut self) -> bool {
        match self {
            Self::Directory(files) => files.peek().is_some(),
            Self::Archive(rows) => rows.peek().is_some(),
        }
    }
}

/// What the list shows.
enum Place {
    Directory(PathBuf),
    Archive(Shelf),
}

pub(super) struct FilePicker {
    layout: crate::settings::Layout,
    /// The directory of the list, or of the archive that is listed.
    directory: PathBuf,
    shelf: Option<Shelf>,
    archives: crate::settings::Archives,
    entries: Vec<Entry>,
    order: Vec<usize>,
    selected: usize,
    first: usize,
    rows: usize,
    name_width: u16,
    indent_files: bool,
    initial_selection: Option<OsString>,
    sort: Sort,
    reverse: bool,
    show_hidden: bool,
    remaining: Option<Remaining>,
    later_page: bool,
    history_available: bool,
    output_selection: bool,
    read_only: bool,
    filter: String,
    filter_input: Option<FilterInput>,
    filter_history: History<String>,
    error: Option<String>,
    help: Option<Help>,
    roots: Option<roots::Chooser>,
    /// Alt+F3: the Devices list. F3 there opens the typed Open Device dialog.
    devices: Option<devices::List>,
    device: Option<device::Prompt>,
    /// Alt+F5: what the selected file is.
    information: Option<SymbolInfo>,
    stored_paths: [Option<PathBuf>; 4],
    /// Ctrl+F10 returns here: the working directory of the session.
    home: PathBuf,
    /// Ctrl+F9: the next file opens with the mode and offset of this one.
    keep_state: bool,
    /// Alt+F9: a file from this list opens as the command line says.
    reuse_options: bool,
    start_options: bool,
    /// Alt+F6: sizes in K, M, G and larger units.
    size_in_units: bool,
    pointer: ListPointer,
    held: HeldModifiers,
}

impl FilePicker {
    fn new(directory: PathBuf, current_file: Option<&Path>) -> Self {
        let initial_selection = current_file
            .filter(|path| path.parent() == Some(directory.as_path()))
            .and_then(Path::file_name)
            .map(OsStr::to_owned);
        Self {
            layout: crate::settings::Layout::default(),
            home: directory.clone(),
            directory,
            shelf: None,
            archives: crate::settings::Archives::default(),
            entries: Vec::new(),
            order: Vec::new(),
            selected: 0,
            first: 0,
            rows: 1,
            name_width: 12,
            indent_files: false,
            initial_selection,
            sort: Sort::Name,
            reverse: false,
            show_hidden: false,
            remaining: None,
            later_page: false,
            history_available: false,
            output_selection: false,
            read_only: false,
            filter: "*".into(),
            filter_input: None,
            filter_history: History::default(),
            error: None,
            help: None,
            roots: None,
            devices: None,
            device: None,
            information: None,
            stored_paths: [None, None, None, None],
            keep_state: false,
            reuse_options: false,
            start_options: false,
            size_in_units: false,
            pointer: ListPointer::default(),
            held: HeldModifiers::default(),
        }
    }

    /// The list of a folder in an archive, before a document is open.
    pub(super) fn listing(shelf: Shelf) -> io::Result<Self> {
        let mut picker = Self::new(std::env::current_dir()?, None);
        picker.show_shelf(shelf, None);
        Ok(picker)
    }

    /// Open `path` chosen in the list. When the path is empty because an
    /// interrupted save reserved its original, `ask` shows the Recovery offer
    /// over the list. `None` keeps the list open, with any error in it.
    fn open(
        &mut self,
        mut editor: Option<&mut Ui<FileSource>>,
        path: &Path,
        ask: impl FnOnce(&mut Self, &mut Option<&mut Ui<FileSource>>, &ReservedPath) -> io::Result<bool>,
    ) -> io::Result<Option<BrowseOutcome>> {
        let error = match FileSource::open(path) {
            Ok(source) => {
                return Ok(Some(BrowseOutcome::Open {
                    source: Box::new(source),
                    restored: false,
                }));
            }
            Err(error) => error,
        };
        let Some(reserved) = ReservedPath::after_open_error(path, &error) else {
            self.report_error(path, &error);
            return Ok(None);
        };
        // Y would leave the current document, so refuse before moving
        // anything, as opening an existing file would.
        if let Some(refusal) = editor
            .as_deref()
            .and_then(super::file_history::switch_refusal)
        {
            self.error = Some(refusal.into());
            return Ok(None);
        }
        if !ask(self, &mut editor, &reserved)? {
            self.error = Some(reserved.kept());
            return Ok(None);
        }
        match reserved.restore() {
            Ok(source) => Ok(Some(BrowseOutcome::Open {
                source: Box::new(source),
                restored: true,
            })),
            Err(message) => {
                self.error = Some(message);
                Ok(None)
            }
        }
    }

    /// The list over the current document, or over an empty screen. Held
    /// Ctrl and Alt show the document's information panel over the list, as
    /// HIEW 8.63 does in every state.
    fn render_over(&mut self, frame: &mut Frame<'_>, editor: Option<&mut Ui<FileSource>>) {
        match editor {
            Some(ui) => {
                ui.render(frame);
                self.render(frame);
                if super::license::holds_panel(self.held.get()) {
                    ui.render_license_panel(frame, frame.area(), self.held.get());
                }
            }
            None => {
                frame.render_widget(Block::default().style(BASE), frame.area());
                self.render(frame);
            }
        }
    }

    fn caret(&self) -> Option<CaretMode> {
        let device = self.device.as_ref().filter(|prompt| prompt.has_caret());
        let filter = self
            .filter_input
            .as_ref()
            .filter(|input| input.has_caret() && self.help.is_none());
        device
            .map(device::Prompt::caret_mode)
            .or(filter.map(FilterInput::caret_mode))
    }

    fn read_action(
        &mut self,
        terminal: &mut Terminal<EditorBackend<impl Write>>,
        guard: &mut TerminalGuard,
        editor: Option<&mut Ui<FileSource>>,
    ) -> io::Result<Action> {
        let panel = editor.is_some() && super::license::holds_panel(self.held.get());
        guard.set_input_caret(if panel { None } else { self.caret() })?;
        guard.draw(terminal, |frame| self.render_over(frame, editor))?;
        let action = loop {
            let event = guard.wait_for_input()?;
            if self.held.track(&event) {
                break Action::Continue;
            }
            match event {
                InputEvent::Terminal(Event::Key(key)) => {
                    let key = self.held.key(key);
                    break self.key(key);
                }
                InputEvent::Terminal(Event::Paste(text)) => {
                    if let Some(prompt) = &mut self.device {
                        prompt.paste(Ok(&text));
                        break Action::Continue;
                    }
                    if let Some(input) = &mut self.filter_input
                        && self.help.is_none()
                        && input.has_caret()
                    {
                        input.paste(Ok(&text));
                        break Action::Continue;
                    }
                }
                #[cfg(windows)]
                InputEvent::PasteRejected(error) => {
                    if let Some(prompt) = &mut self.device {
                        prompt.paste(Err(error));
                        break Action::Continue;
                    }
                    if let Some(input) = &mut self.filter_input
                        && self.help.is_none()
                        && input.has_caret()
                    {
                        input.paste(Err(error));
                        break Action::Continue;
                    }
                }
                InputEvent::Terminal(Event::Mouse(event)) if guard.mouse_enabled => {
                    if let Some(action) = self.mouse(event, Instant::now()) {
                        break action;
                    }
                }
                InputEvent::Terminal(Event::Resize(_, _)) => {
                    self.reset_pointer();
                    break Action::Continue;
                }
                #[cfg(unix)]
                InputEvent::Resumed => {
                    super::redraw_terminal(terminal)?;
                    self.reset_pointer();
                    break Action::Continue;
                }
                _ => {}
            }
        };
        Ok(action)
    }

    fn selected_name(&self) -> Option<&OsStr> {
        self.order
            .get(self.selected)
            .map(|index| self.entries[*index].name.as_os_str())
    }

    fn reload(&mut self) {
        let selection = self
            .initial_selection
            .take()
            .or_else(|| self.selected_name().map(OsStr::to_owned));
        self.load_directory(self.directory.clone(), selection.as_deref());
    }

    fn load_directory(&mut self, directory: PathBuf, selection: Option<&OsStr>) {
        match fs::read_dir(&directory) {
            Ok(files) => {
                let files = Remaining::Directory(Box::new(files.peekable()));
                self.load_page(Place::Directory(directory), files, selection, false);
            }
            Err(error) => self.report_error(&directory, &error),
        }
    }

    fn next_page(&mut self) {
        if let Some(files) = self.remaining.take() {
            let place = match &self.shelf {
                Some(shelf) => Place::Archive(shelf.clone()),
                None => Place::Directory(self.directory.clone()),
            };
            self.load_page(place, files, None, true);
        }
    }

    fn load_page(
        &mut self,
        place: Place,
        mut files: Remaining,
        selection: Option<&OsStr>,
        later_page: bool,
    ) {
        let entries = match (&place, &mut files) {
            (Place::Directory(directory), Remaining::Directory(files)) => {
                match read_page(directory, files) {
                    Ok(entries) => entries,
                    Err(error) => {
                        let directory = directory.clone();
                        return self.report_error(&directory, &error);
                    }
                }
            }
            (_, Remaining::Archive(rows)) => shelf::page(rows),
            (Place::Archive(_), Remaining::Directory(_)) => {
                unreachable!("an archive lists its own rows")
            }
        };
        match place {
            Place::Directory(directory) => {
                self.directory = directory;
                self.shelf = None;
            }
            Place::Archive(shelf) => self.shelf = Some(shelf),
        }
        self.entries = entries;
        self.remaining = files.more().then_some(files);
        self.later_page = later_page;
        self.reorder(selection);
        if later_page && self.order.len() > 1 && self.selected_name() == Some(OsStr::new("..")) {
            self.selected = 1;
            self.scroll();
        }
    }

    fn report_error(&mut self, path: &Path, error: &io::Error) {
        self.error = Some(format!(
            "{}: {}",
            escaped_native_name(path.as_os_str()),
            escaped_text(&error.to_string())
        ));
    }

    fn reorder(&mut self, selection: Option<&OsStr>) {
        let mask = filter::FilenameMask::new(&self.filter);
        let marks = self.file_markers();
        self.order = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                (self.shelf.is_some()
                    || marks && !self.output_selection
                    || entry.kind != EntryKind::Other)
                    && (self.show_hidden || !entry.hidden)
                    && (entry.directory()
                        || self.filter == "*"
                        || mask.matches(&entry.name.to_string_lossy()))
            })
            .map(|(index, _)| index)
            .collect();
        if self.sort != Sort::DirectoryOrder {
            let entries = &self.entries;
            self.order.sort_unstable_by(|left, right| {
                let a = &entries[*left];
                let b = &entries[*right];
                let name = || {
                    a.name_key
                        .cmp(&b.name_key)
                        .then_with(|| a.name.cmp(&b.name))
                };
                let order = match self.sort {
                    Sort::Extension => a.extension_key.cmp(&b.extension_key).then_with(name),
                    Sort::Time => b.modified.cmp(&a.modified).then_with(name),
                    Sort::Size => a.size.cmp(&b.size).then_with(name),
                    Sort::Name | Sort::DirectoryOrder => name(),
                };
                (b.kind == EntryKind::Up)
                    .cmp(&(a.kind == EntryKind::Up))
                    .then_with(|| b.directory().cmp(&a.directory()))
                    .then(if self.reverse { order.reverse() } else { order })
            });
        }
        self.indent_files = marks
            && self
                .order
                .iter()
                .any(|index| self.entries[*index].kind == EntryKind::Directory);
        self.name_width = 12;
        for entry in &self.entries {
            let prefix = entry.prefix(marks, self.indent_files);
            self.name_width = self.name_width.max(
                entry
                    .screen_width
                    .saturating_add(u16::from(prefix.is_some())),
            );
        }
        self.selected = selection
            .and_then(|name| {
                self.order
                    .iter()
                    .position(|index| self.entries[*index].name == name)
            })
            .unwrap_or(0);
        self.scroll();
    }

    fn file_markers(&self) -> bool {
        self.layout.wide && self.shelf.is_none()
    }

    fn scroll(&mut self) {
        self.first = self
            .first
            .clamp(self.selected.saturating_sub(self.rows - 1), self.selected);
        self.first = self.first.min(self.order.len().saturating_sub(self.rows));
    }

    /// The plain layer of the bar.
    fn bindings(&self) -> [Binding<FileCommand>; 11] {
        use FileCommand::*;
        [
            Binding::help_key(ShowHelp),
            Binding::new(2, "Hidden", Hidden).documented("Show or hide hidden entries"),
            Binding::new(3, "byName", SortBy(Sort::Name)).documented("Sort by filename"),
            Binding::new(4, "byExt", SortBy(Sort::Extension)).documented("Sort by extension"),
            Binding::new(5, "byTime", SortBy(Sort::Time)).documented("Sort by modification time"),
            Binding::new(6, "Size", SortBy(Sort::Size)).documented("Sort by size"),
            Binding::new(7, "Unsort", SortBy(Sort::DirectoryOrder))
                .documented("Use filesystem listing order"),
            Binding::new(8, "Revers", Reverse).documented("Reverse the active sort"),
            Binding::new(9, "FilHis", History)
                .documented("Open file history")
                .disabled_if(
                    !self.history_available,
                    if self.output_selection {
                        "History is unavailable when selecting output"
                    } else {
                        "Open a file before using History"
                    },
                ),
            Binding::new(10, "Filter", Filter).documented("Edit the filename mask"),
            if self.remaining.is_some() {
                Binding::new(12, "More", NextPage)
                    .documented("Read the next batch of a large directory")
            } else {
                Binding::new(12, "", NextPage)
            },
        ]
    }

    /// The Ctrl and Alt layers, as HIEW 8.63 labels them.
    fn path_bindings(&self) -> [Binding<FileCommand>; 19] {
        use FileCommand::*;
        let root_action = if cfg!(windows) {
            "Choose an assigned Windows drive"
        } else {
            "Choose a mounted filesystem"
        };
        let root = |key| {
            Binding::new(key, "Drive", Roots)
                .modified(KeyModifiers::ALT)
                .documented(root_action)
        };
        let store = |slot| {
            Binding::new(1 + 2 * slot as u8, "Store", StorePath(slot))
                .modified(KeyModifiers::CONTROL)
                .documented("Store this directory")
        };
        let recall = |slot: usize, label| {
            Binding::new(2 + 2 * slot as u8, label, RecallPath(slot))
                .modified(KeyModifiers::CONTROL)
                .documented("Return to the stored directory")
                .disabled_if(self.stored_paths[slot].is_none(), "This path slot is empty")
        };
        [
            root(1),
            root(2),
            Binding::new(3, "Device", Device)
                .modified(KeyModifiers::ALT)
                .documented("List the devices of this host")
                .disabled_if(self.output_selection, "Select an ordinary output file"),
            Binding::new(4, "ReRead", Reload)
                .modified(KeyModifiers::ALT)
                .documented("Reload the current directory"),
            Binding::new(5, "Info", Information)
                .modified(KeyModifiers::ALT)
                .documented("Say what the selected file is")
                .disabled_if(self.output_selection, "Select an ordinary output file"),
            Binding::new(6, "SizeKb", SizeInUnits)
                .modified(KeyModifiers::ALT)
                .documented("Show sizes in bytes or in K, M and G"),
            Binding::new(7, "Archiv", OpenAs(Purpose::List))
                .modified(KeyModifiers::ALT)
                .documented("List the members of the selected archive")
                .disabled_if(self.output_selection, "Select an ordinary output file"),
            Binding::new(8, "Bytes", OpenAs(Purpose::Bytes))
                .modified(KeyModifiers::ALT)
                .documented("Open the bytes of the selected file")
                .disabled_if(self.output_selection, "Select an ordinary output file"),
            Binding::new(
                9,
                if self.reuse_options {
                    "ArgOff"
                } else {
                    "ArgOn"
                },
                ReuseOptions,
            )
            .modified(KeyModifiers::ALT)
            .documented(if self.reuse_options {
                "Open files without the start options"
            } else {
                "Open files with the options of the command line"
            })
            .disabled_if(!self.start_options, "The command line has no start options"),
            store(0),
            recall(0, "recal0"),
            store(1),
            recall(1, "recal1"),
            store(2),
            recall(2, "recal2"),
            store(3),
            recall(3, "recal3"),
            Binding::new(
                9,
                if self.keep_state { "StaOff" } else { "StaOn" },
                KeepState,
            )
            .modified(KeyModifiers::CONTROL)
            .documented(if self.keep_state {
                "Open the next file in its own mode"
            } else {
                "Keep this mode and offset for the next file"
            }),
            Binding::new(10, "Home", Home)
                .modified(KeyModifiers::CONTROL)
                .documented("Return to the working directory"),
        ]
    }

    /// Whether the next file opens with the mode and offset of this one.
    pub(super) fn keeps_state(&self) -> bool {
        self.keep_state
    }

    /// Whether files open with the options of the command line.
    pub(super) fn reuses_options(&self) -> bool {
        self.reuse_options
    }

    /// Ctrl+F10 returns to this directory.
    fn set_home(&mut self, home: PathBuf) {
        self.home = home;
    }

    fn reset_pointer(&mut self) {
        self.pointer.reset();
        if let Some(chooser) = &mut self.roots {
            chooser.reset_pointer();
        }
        if let Some(list) = &mut self.devices {
            list.reset_pointer();
        }
    }

    fn device_selection(&mut self, selection: devices::Selection) -> Action {
        match selection {
            devices::Selection::Continue => {}
            devices::Selection::Cancel => self.devices = None,
            devices::Selection::TypePath => self.device = Some(device::Prompt::new()),
            // HIEW 8.63 opens the selected volume at once; hiewbie opens it read-only.
            devices::Selection::Open(device) => {
                match FileSource::open_device(&device.path, DeviceOpenMode::ReadOnly) {
                    Ok(source) => {
                        self.devices = None;
                        return Action::UseDevice(source);
                    }
                    Err(error) => {
                        self.error = Some(escaped_text(&format!(
                            "Cannot open {}. {error}",
                            device.label
                        )));
                    }
                }
            }
        }
        Action::Continue
    }

    fn root_selection(&mut self, selection: roots::Selection) -> Action {
        match selection {
            roots::Selection::Continue => {}
            roots::Selection::Cancel => self.roots = None,
            roots::Selection::Open(path) => {
                self.roots = None;
                self.load_directory(path, None);
            }
        }
        Action::Continue
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        if key.kind == KeyEventKind::Release {
            return Action::Continue;
        }
        self.pointer.reset();
        if let Some(information) = self.information.take() {
            self.information = information.key(key);
            return Action::Continue;
        }
        if let Some(mut prompt) = self.device.take() {
            let (action, retain) = prompt.key(key, self.read_only, super::clipboard::read);
            if retain {
                self.device = Some(prompt);
            }
            if matches!(action, Action::UseDevice(_)) {
                self.devices = None;
            }
            return action;
        }
        if let Some(list) = &mut self.devices {
            if self.error.take().is_some() {
                return Action::Continue;
            }
            let selection = list.key(key);
            return self.device_selection(selection);
        }
        if let Some(chooser) = &mut self.roots {
            let selection = chooser.key(key);
            return self.root_selection(selection);
        }
        if self.help.is_none()
            && let Some(input) = &mut self.filter_input
            && input.clipboard_key(key)
        {
            return Action::Continue;
        }
        let Some(key) = Help::route_key(&mut self.help, key) else {
            return Action::Continue;
        };
        if let Some(mut input) = self.filter_input.take() {
            if !input.has_caret() {
                input.edit(key, &self.filter_history);
                self.filter_input = Some(input);
            } else if modal_keys::action(modal_keys::HELP_KEYS, key).is_some() {
                self.help = Some(Help::new(HelpTopic::FileFilter));
                self.filter_input = Some(input);
            } else if key.code == KeyCode::Enter && key.modifiers.is_empty() {
                let selection = self.selected_name().map(OsStr::to_owned);
                self.filter = input.finish();
                self.filter_history.remember(self.filter.clone());
                self.reorder(selection.as_deref());
            } else if key.code != KeyCode::Esc && !is_control_char(key, 'c') {
                input.edit(key, &self.filter_history);
                self.filter_input = Some(input);
            }
            return Action::Continue;
        }
        if self.error.take().is_some() {
            return Action::Continue;
        }
        if is_control_char(key, 'c') {
            return Action::Close;
        }
        if let Some(command) = modal_keys::action(&self.bindings(), key)
            .or_else(|| modal_keys::action(&self.path_bindings(), key))
        {
            use FileCommand::*;
            match command {
                Ok(ShowHelp) => {
                    self.help = Some(
                        Help::new(HelpTopic::Files {
                            more: self.remaining.is_some(),
                        })
                        .with_bindings(&self.bindings())
                        .with_function_rows(self.path_bindings().iter().filter_map(Binding::help)),
                    );
                }
                Ok(History) => return Action::History,
                Ok(Filter) => self.filter_input = Some(FilterInput::new(&self.filter)),
                Ok(Reload) => return self.reread(),
                Ok(OpenAs(purpose)) => {
                    if let Some(opening) = self.selected_file(purpose) {
                        return Action::Follow {
                            opening,
                            selection: None,
                        };
                    }
                }
                Ok(Information) => {
                    if let Some(opening) = self.selected_file(Purpose::Bytes) {
                        return Action::Describe(opening);
                    }
                }
                Ok(NextPage) => self.next_page(),
                // F3 Path stays reachable when the host cannot list its devices.
                Ok(Device) => match devices::List::host() {
                    Ok(list) => self.devices = Some(list),
                    Err(error) => {
                        self.devices = Some(devices::List::new(Vec::new()));
                        self.error = Some(escaped_text(&format!("Cannot list devices. {error}")));
                    }
                },
                Ok(Roots) => match roots::Chooser::host(&self.directory) {
                    Ok(chooser) => self.roots = Some(chooser),
                    Err(error) => {
                        self.error = Some(escaped_text(&format!("Cannot list file roots. {error}")))
                    }
                },
                Ok(StorePath(slot)) => self.stored_paths[slot] = Some(self.location()),
                // HIEW selects the first row of a recalled or home directory.
                Ok(RecallPath(slot)) => {
                    if let Some(directory) = self.stored_paths[slot].clone() {
                        return self.visit(directory);
                    }
                }
                Ok(Home) => self.load_directory(self.home.clone(), None),
                Ok(KeepState) => self.keep_state = !self.keep_state,
                Ok(ReuseOptions) => self.reuse_options = !self.reuse_options,
                Ok(SizeInUnits) => self.size_in_units = !self.size_in_units,
                Ok(command @ (Hidden | SortBy(_) | Reverse)) => self.change_order(command),
                Err(_) => {}
            }
            return Action::Continue;
        }
        if !key.modifiers.is_empty() {
            return Action::Continue;
        }
        let last = self.order.len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => return Action::Close,
            KeyCode::Enter => return self.open_selected(),
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(self.rows),
            KeyCode::PageDown if self.selected == last => self.next_page(),
            KeyCode::PageDown => self.selected = (self.selected + self.rows).min(last),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = last,
            _ => {}
        }
        self.scroll();
        Action::Continue
    }

    fn mouse(&mut self, event: MouseEvent, now: Instant) -> Option<Action> {
        if let Some(device) = &mut self.device {
            if device.help.as_mut()?.mouse(event, now)? {
                device.help = None;
            }
            return Some(Action::Continue);
        }
        if let Some(list) = &mut self.devices {
            if self.error.is_some() {
                return None;
            }
            let selection = list.mouse(event, now)?;
            return Some(self.device_selection(selection));
        }
        if let Some(chooser) = &mut self.roots {
            let selection = chooser.mouse(event, now)?;
            return Some(self.root_selection(selection));
        }
        if let Some(help) = &mut self.help {
            if help.mouse(event, now)? {
                self.help = None;
            }
            return Some(Action::Continue);
        }

        let key = match self.pointer.gesture(event, now)? {
            ListGesture::Select(row) => {
                self.selected = row;
                self.scroll();
                return Some(Action::Continue);
            }
            ListGesture::Activate(row) => {
                self.selected = row;
                KeyCode::Enter
            }
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Close => KeyCode::Esc,
        };
        Some(self.key(KeyEvent::new(key, KeyModifiers::NONE)))
    }

    fn change_order(&mut self, command: FileCommand) {
        let selection = self.selected_name().map(OsStr::to_owned);
        match command {
            FileCommand::Hidden => self.show_hidden = !self.show_hidden,
            FileCommand::Reverse => self.reverse = !self.reverse,
            FileCommand::SortBy(sort) => self.sort = sort,
            _ => unreachable!("Only ordering commands can reach this handler"),
        }
        self.reorder(selection.as_deref());
    }

    fn open_selected(&mut self) -> Action {
        let Some(entry) = self
            .order
            .get(self.selected)
            .map(|index| &self.entries[*index])
        else {
            return Action::Continue;
        };
        if self.shelf.is_some() {
            return self.open_row();
        }
        match entry.kind {
            EntryKind::Up => {
                if let Some(parent) = self.directory.parent() {
                    let selection = self.directory.file_name().map(OsStr::to_owned);
                    self.load_directory(parent.to_path_buf(), selection.as_deref());
                }
            }
            EntryKind::Directory => self.load_directory(self.directory.join(&entry.name), None),
            EntryKind::File => {
                return Action::Open(self.directory.join(&entry.name));
            }
            EntryKind::Other => self.error = Some("Select a regular file or directory".into()),
        }
        Action::Continue
    }

    fn render(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        if area.is_empty() {
            self.pointer.frame(Rect::default(), 0, 0, Rect::default());
            return;
        }
        let details_width = self.details_width();
        let other_width = SIZE_WIDTH + 30 + details_width as u16;
        // The layout already reserves two cells per side outside the frame.
        // Leave four on each side as HIEW does, even for long directories.
        let name_width = self
            .name_width
            .min(area.width.saturating_sub(other_width + 4).max(12));
        let centered = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        );
        let surface = dialog_surface_layout(
            frame,
            centered,
            name_width.saturating_add(other_width),
            area.height.saturating_sub(4).max(5),
            Line::default(),
            HEADER,
        );
        render_caption(frame, surface.content, self.location().as_os_str());
        let body = surface.content.inner(Margin::new(1, 0));
        self.rows = usize::from(body.height).max(1);
        self.scroll();
        if self.filter_input.is_none()
            && self.help.is_none()
            && self.error.is_none()
            && self.roots.is_none()
            && self.devices.is_none()
            && self.information.is_none()
        {
            self.pointer
                .frame(body, self.first, self.order.len(), surface.close);
        }

        if !body.is_empty() {
            let marker = if self.remaining.is_some() {
                "+ F12 More"
            } else {
                self.filter.as_str()
            };
            let width = (marker.len() as u16).min(body.width);
            let x = body.x + (body.width - width) / 2;
            frame.render_widget(
                Paragraph::new(marker).style(HEADER),
                Rect::new(x, body.bottom(), width, 1),
            );
            for (row, index) in self
                .order
                .iter()
                .enumerate()
                .skip(self.first)
                .take(usize::from(body.height))
            {
                render_entry(
                    frame,
                    Rect::new(body.x, body.y + (row - self.first) as u16, body.width, 1),
                    &self.entries[*index],
                    self.entries[*index].prefix(self.file_markers(), self.indent_files),
                    [name_width, details_width as u16],
                    self.size_in_units,
                    row == self.selected,
                );
            }
        }
        let bar = Rect::new(area.x, area.bottom() - 1, area.width, 1);
        if let Some(list) = &mut self.devices {
            list.render(frame, area);
        }
        if let Some(device) = &mut self.device {
            modal_keys::render(frame, bar, device.functions(self.read_only), Bar::Wide);
            device.render(frame);
            if let Some(help) = &mut device.help {
                help.render(frame, area, self.layout);
            }
            return;
        }
        if let Some(input) = &self.filter_input {
            let close = input.render(frame, area, self.help.is_none(), &self.filter_history);
            if self.help.is_none() && input.has_caret() {
                self.pointer.frame(Rect::default(), 0, 0, close);
            }
        }
        if let Some(help) = &mut self.help {
            render_full_function_bar(frame, bar, &[""; 12], &[]);
            help.render(frame, area, self.layout);
        } else if self.devices.is_some() {
            // HIEW's bar is blank, also with a modifier held; F3 is an addition.
            modal_keys::render_layer(frame, bar, devices::KEYS, Bar::Wide, self.held.layer());
        } else if let Some(roots) = &mut self.roots {
            render_full_function_bar(frame, bar, &[""; 12], &[]);
            roots.render(frame, area);
        } else if let Some(input) = &self.filter_input {
            let bindings = if input.has_caret() {
                modal_keys::HELP_KEYS
            } else {
                &[]
            };
            modal_keys::render(frame, bar, bindings, Bar::Wide);
        } else {
            let layers: Vec<_> = self
                .bindings()
                .into_iter()
                .chain(self.path_bindings())
                .collect();
            modal_keys::render_layer(frame, bar, &layers, Bar::Wide, self.held.layer());
        }
        if let Some(information) = &self.information {
            render_full_function_bar(frame, bar, &[""; 12], &[]);
            let close = information.render_closable(frame, area);
            self.pointer.frame(Rect::default(), 0, 0, close);
        }
        if let Some(error) = &self.error {
            let error_box = dialog_surface_layout(frame, area, 66, 7, Line::default(), ERROR);
            self.pointer.frame(Rect::default(), 0, 0, error_box.close);
            frame.render_widget(
                Paragraph::new(error.as_str())
                    .wrap(ratatui::widgets::Wrap { trim: true })
                    .style(ERROR),
                error_box.content,
            );
        }
    }
}

fn read_page(path: &Path, files: &mut Peekable<fs::ReadDir>) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    if path.parent().is_some() {
        entries.push(Entry::up(attributes::HEADING));
    }
    for entry in files.by_ref().take(MAX_ENTRIES) {
        let entry = entry?;
        // A concurrent rename need not hide the rest of the directory.
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let resolved = if metadata.is_symlink() {
            match fs::metadata(entry.path()) {
                Ok(target) => Some(target),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
                {
                    None
                }
                Err(_) => continue,
            }
        } else {
            None
        };
        let target = if metadata.is_symlink() {
            resolved.as_ref()
        } else {
            Some(&metadata)
        };
        entries.push(Entry::native(entry.file_name(), &metadata, target));
    }
    Ok(entries)
}

/// HIEW centers the directory on the top border with at least one border
/// cell on each side, and shows the end of a name that does not fit.
fn render_caption(frame: &mut Frame<'_>, content: Rect, directory: &OsStr) {
    let room = usize::from(content.width.saturating_sub(2));
    if room == 0 || content.y == 0 {
        return;
    }
    let caption = escaped_native_name(directory);
    let mut width = 0;
    let mut start = caption.len();
    for (index, character) in caption.char_indices().rev() {
        let cells = Line::raw(&caption[index..index + character.len_utf8()]).width();
        if width + cells > room {
            break;
        }
        width += cells;
        start = index;
    }
    let width = width as u16;
    frame.render_widget(
        Paragraph::new(&caption[start..]).style(HEADER),
        Rect::new(
            content.x + (content.width - width) / 2,
            content.y - 1,
            width,
            1,
        ),
    );
}

/// The size column: bytes, or with `units` the size in K below one M, then
/// in M, G and larger units, as `1,468 K`. HIEW also uses units for a size
/// that does not fit in 32 bits. It divides the size in the next smaller
/// unit, cut to a whole number, so the three digits after the comma are
/// thousandths cut rather than rounded: 9,999,999,999 bytes are 9,536 M
/// and so `9,312 G`.
fn size_cell(size: u64, units: bool) -> String {
    if !units && size <= u64::from(u32::MAX) {
        return size.to_string();
    }
    if size == 0 {
        return "0 K".into();
    }
    let mut names = ['K', 'M', 'G', 'T', 'P', 'E'].into_iter().peekable();
    let mut name = 'K';
    let mut lower = size;
    while let Some(next) = names.next() {
        name = next;
        if lower < 1024 * 1024 || names.peek().is_none() {
            break;
        }
        lower >>= 10;
    }
    format!("{},{:03} {name}", lower / 1024, lower % 1024 * 1000 / 1024)
}

fn render_entry(
    frame: &mut Frame<'_>,
    area: Rect,
    entry: &Entry,
    prefix: Option<char>,
    [name_width, details_width]: [u16; 2],
    size_in_units: bool,
    selected: bool,
) {
    let name_width = name_width.min(area.width);
    let style = if selected { FOCUSED_ROW } else { BODY };
    let size = match entry.kind {
        EntryKind::Up => ">UP---DIR<".into(),
        EntryKind::Directory => ">SUB--DIR<".into(),
        EntryKind::File => entry
            .size
            .map_or_else(String::new, |size| size_cell(size, size_in_units)),
        EntryKind::Other => String::new(),
    };
    let (date, time) = if entry.kind == EntryKind::Up {
        ("---Date---".into(), "--Time--".into())
    } else {
        timestamp::columns(entry.modified, entry.clock_time)
    };
    let marker_width = u16::from(prefix.is_some());
    let edge = if entry.screen_width.saturating_add(marker_width) > name_width {
        '►'
    } else {
        '│'
    };
    let rest = format!(
        "{edge}{size:>width$}│{:<details$}│{date}│{time}",
        entry.details,
        width = usize::from(SIZE_WIDTH),
        details = usize::from(details_width),
    );
    frame.render_widget(Block::default().style(style), area);
    let name = match prefix {
        Some(marker) => Line::from(vec![
            Span::raw(marker.to_string()),
            Span::raw(entry.display.as_str()),
        ]),
        None => Line::raw(entry.display.as_str()),
    };
    frame.render_widget(
        Paragraph::new(name).style(style),
        Rect::new(area.x, area.y, name_width, 1),
    );
    frame.render_widget(
        Paragraph::new(rest).style(style),
        Rect::new(
            area.x + name_width,
            area.y,
            area.width.saturating_sub(name_width),
            1,
        ),
    );
}

#[cfg(test)]
#[path = "file_picker/path_tests.rs"]
mod path_tests;

#[cfg(all(test, not(target_os = "freebsd")))]
#[path = "file_picker/shelf_tests.rs"]
mod shelf_tests;

#[cfg(test)]
#[path = "file_picker/tests.rs"]
mod tests;

#[cfg(all(test, unix))]
#[path = "file_picker/restore_tests.rs"]
mod restore_tests;

#[cfg(test)]
pub(super) use tests::{bar_row, bar_slots, record_inventory};
