use std::{
    cell::{Cell, RefCell},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

use hiewbie::file::{self, FileSource};
use hiewbie_core::extensions::{
    Action, ActionKey, AnalysisManifest, ArgumentKind, Artifact, Catalog, DOCUMENT_WORD, Decision,
    Descriptor, Entry, Grants, KeyLayer, Operation, OutputKind, Permission, ProposedEdit,
    ResidentView, ResidentViewKind, RowCommand,
};
use hiewbie_core::format_view::{ContributedFormatView, ViewChoice};
use hiewbie_core::formats::FileRange;
use hiewbie_core::{ByteSource, Command, DocumentRevision, ExtensionFindingActions, FileOffset};
use hiewbie_plugin::{
    Analysis, ContextSnapshot, Finding, FollowStep, Follower, Given, LinkedPart,
    MAX_VIEW_ROW_CHARS, News, Plugin, Rejection, Report, Request, RowEffect, RowStyle, ViewEvent,
    ViewKey, ViewRow, ViewSize, abi2, context as plugin_context, context_events, field_at,
    field_row,
};
use ratatui::{
    Frame, Terminal,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent},
    layout::{Margin, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph},
};

use crate::clipboard::{self, Copied};
use crate::extension_program::program_name;
use crate::extension_run::{
    Choice, Outside, PendingRun, Question, ResidentRunTarget, RunError, load_module,
    read_argument_file, read_artifact,
};
use crate::settings::cursor::CaretMode;
use crate::settings::extension_data;

mod catalog;
mod installed;
mod letters;
mod native;
mod pixels;
pub(super) mod screen;
use catalog::{Info, Row, RowState, Unloaded};
pub(super) use installed::Checked;
use installed::Package;
use pixels::PixelView;

use super::analysis::AnalysisPage;
use super::annotations::mark_style;
use super::field::{History, TextField};
use super::file_picker::utc_time;
use super::hem::CLIPPED;
use super::hex_view::BYTE_BODY;
use super::list_window::{ListWindow, ROW, first_row, fitted_lines, row_style, text_width};
use super::modal_keys::{self, Bar, Binding, NamedKey};
use super::mouse::{ListGesture, ListPointer, set_progress_close};
use super::render::{self, FOCUSED_ROW, HEADER, PANEL, YES_OR_NO, list_surface_layout, popup, row};
use super::{
    Dialog, EditorBackend, Help, HelpTopic, TerminalGuard, Ui, UiAction, escaped_text,
    is_control_char, redraw_after_worker_resume, save,
};

#[derive(Clone, Copy)]
pub(super) enum ExtensionAction {
    Help,
    /// F2: load an HXE file or register a native library path.
    Load,
    Rescan,
    Unload,
    /// F10: the selected entry that is not loaded.
    LoadSelected,
    /// F11 in the catalog: the selected entry, as Enter.
    Run,
    Hidden,
    Info,
    Allow,
    Deny,
    Always,
    Never,
    Forget,
    Mark,
    Keep,
    Follow,
    Save,
    Append,
    Header,
}

const HELP_KEYS: &[Binding<ExtensionAction>] = &[Binding::help_key(ExtensionAction::Help)];

const REVIEW_KEYS: &[Binding<ExtensionAction>] = &[
    Binding::help_key(ExtensionAction::Help),
    Binding::new(5, "Allow", ExtensionAction::Allow)
        .documented("Apply, and apply this module's later proposals until it unloads"),
    Binding::new(8, "Deny", ExtensionAction::Deny)
        .documented("Discard, and discard this module's later proposals until it unloads"),
    Binding::new(5, "Always", ExtensionAction::Always)
        .modified(KeyModifiers::ALT)
        .documented("Apply, and save the decision to apply this module's proposals"),
    Binding::new(8, "Never", ExtensionAction::Never)
        .modified(KeyModifiers::ALT)
        .documented("Discard, and save the decision to discard this module's proposals"),
];

const REQUEST_KEYS: &[Binding<ExtensionAction>] = &[
    Binding::help_key(ExtensionAction::Help),
    Binding::new(5, "Allow", ExtensionAction::Allow)
        .documented("Allow it, and the same server or command of this module until it unloads"),
    Binding::new(8, "Deny", ExtensionAction::Deny)
        .documented("Refuse it, and the same server or command of this module until it unloads"),
    Binding::new(5, "Always", ExtensionAction::Always)
        .modified(KeyModifiers::ALT)
        .documented("Allow it, and save the decision for this module and server or program"),
    Binding::new(8, "Never", ExtensionAction::Never)
        .modified(KeyModifiers::ALT)
        .documented("Refuse it, and save the decision for this module and server or program"),
];

const MARK_KEY: Binding<ExtensionAction> = Binding::new(3, "Mark", ExtensionAction::Mark)
    .documented("Underline and label the findings until the document changes");
const CLEAR_MARKS_KEY: Binding<ExtensionAction> = Binding::new(3, "Clear", ExtensionAction::Mark)
    .documented("Remove this extension's marks from the views");
const KEEP_KEY: Binding<ExtensionAction> = Binding::new(4, "Keep", ExtensionAction::Keep)
    .documented("Add the findings to Names as names and comments");
const REMOVE_KEPT_KEY: Binding<ExtensionAction> = Binding::new(4, "Remove", ExtensionAction::Keep)
    .documented("Remove this extension's earlier findings from Names");

const SAVE_KEY: Binding<ExtensionAction> = Binding::new(2, "Save", ExtensionAction::Save)
    .documented("Save what the extension derived to a new file");

/// The view the header command opened instead of the editor's own.
const HEADER_KEY: Binding<ExtensionAction> = Binding::new(8, "Header", ExtensionAction::Header)
    .documented("Show the editor's own header page for this file");

/// The keys of the prompt for the path of derived output.
const PATH_KEYS: &[Binding<ExtensionAction>] = &[
    Binding::help_key(ExtensionAction::Help),
    Binding::new(2, "Append", ExtensionAction::Append)
        .documented("Add the output to the end of the file, or create it"),
];

/// Directory entries examined in one scan. A larger directory is reported
/// instead of read, so a scan stays bounded and its order deterministic.
const MAX_DIRECTORY_ENTRIES: usize = 1024;

/// Manifests found in the extension directory, and the ones that failed.
#[derive(Default)]
pub(super) struct Discovery {
    native: Vec<native::Module>,
    /// The whole directory is loaded, not only what the open files need.
    done: bool,
    /// The plugins that can claim a file, read when the first file opens.
    packages: Option<Vec<Package>>,
    /// Ids of catalog rows that came from the directory.
    loaded: Vec<String>,
    /// File name and error of each extension that did not load.
    pub(super) failures: Vec<(String, String)>,
    /// The file of each failure, in the same order, for F10. A failure that
    /// is not an extension file, such as an unreadable directory, has none.
    failure_paths: Vec<Option<PathBuf>>,
    /// The file each local extension came from, by ID.
    paths: Vec<(String, PathBuf)>,
    /// Local extensions that F9 unloaded. Their rows stay, without a bullet.
    unloaded: Vec<Unloaded>,
    /// IDs of local rows in the order they first appeared, so that a row
    /// keeps its place when F9 unloads it and F10 loads it again.
    order: Vec<String>,
    /// How the last run of each extension ended, by ID.
    results: Vec<(String, String)>,
    /// The letters that run an entry from the open list.
    letters: letters::Letters,
}

impl Discovery {
    fn push_failure(&mut self, file: String, error: String, path: Option<PathBuf>) {
        self.failures.push((file, error));
        self.failure_paths.push(path);
    }

    fn clear_failures(&mut self) {
        self.failures.clear();
        self.failure_paths.clear();
    }

    fn path(&self, id: &str) -> Option<&Path> {
        self.paths
            .iter()
            .find_map(|(known, path)| (known == id).then_some(path.as_path()))
    }

    fn result(&self, id: &str) -> Option<&str> {
        self.results
            .iter()
            .find_map(|(known, result)| (known == id).then_some(result.as_str()))
    }

    fn record_result(&mut self, id: &str, result: String) {
        self.results.retain(|(known, _)| known != id);
        self.results.push((id.to_owned(), result));
    }
}

#[derive(Default)]
pub(super) struct ExtensionPicker {
    pub(super) help: Option<Help>,
    selected: usize,
    /// The extension to load or, over results, the file to save output to.
    path: Option<TextField>,
    /// The values to enter before the selected extension runs.
    form: Option<Box<ArgumentForm>>,
    pub(super) error: Option<String>,
    pointer: ListPointer,
    results: Option<Box<Results>>,
    pending: Option<Box<PendingRun>>,
    /// A run that waits until the user decides about its request or program.
    question: Option<Box<PendingRun>>,
    /// The header command opened this, so the results close to the view.
    format: bool,
    /// An ordinary contributed command opened this, so its top-level form and
    /// results close to the editor instead of exposing the F11 catalog.
    command_origin: bool,
    /// An original HEM module that asks for its grant, runs or waits for
    /// review.
    pub(super) hem: Option<Box<super::hem::HemDialog>>,
    native: Option<Box<native::Invocation>>,
    /// The reply to a key of a pixels view proposed the bytes under review,
    /// so the decision closes to that view.
    cells: bool,
    /// F5 shows the entries that are not loaded, as HIEW's Hidden.
    hidden: bool,
    /// The read-only F6 box over the list.
    info: Option<Box<Info>>,
    /// What the selected row allows, refreshed before keys and drawing.
    list: RowState,
}

/// What the catalog lists, and the state it shows for each entry.
pub(super) struct Entries<'a> {
    pub(super) catalog: &'a Catalog,
    /// Failures, unloaded rows, files and results from the extension directory.
    pub(super) discovery: &'a Discovery,
    pub(super) grants: &'a Grants,
    /// The id of the extension that follows the cursor.
    pub(super) following: Option<&'a str>,
    pub(super) hem: &'a super::hem::HemModules,
    /// The extension directory, shown in the bottom frame.
    pub(super) directory: Option<&'a Path>,
}

/// A loaded analysis module, kept beside its catalog entry.
pub(super) struct LoadedPlugin {
    id: String,
    plugin: Arc<Plugin>,
    /// What the user entered for the last run, to start the next form with.
    arguments: Option<Vec<String>>,
}

impl LoadedPlugin {
    /// An argument can name a host file or a selection in the parent.
    pub(super) fn for_member(&self) -> Self {
        Self {
            id: self.id.clone(),
            plugin: Arc::clone(&self.plugin),
            arguments: None,
        }
    }
}

/// A stateful nonmodal view. Its guest is kept between context updates while
/// the ordinary editor remains available beside it.
pub(super) struct ResidentExtension {
    view: ResidentView,
    results: Results,
    context: ContextSnapshot,
    pub(super) focused: bool,
    pending: Option<Box<PendingRun>>,
    stopped: Option<String>,
    pointer: ListPointer,
    /// The grid of a pixels view, which it shows instead of rows.
    pixels: Option<Box<PixelView>>,
    help: Option<Help>,
    /// The last drawing was a window over the document, not a pane beside it.
    window: bool,
}

#[cfg(test)]
impl ResidentExtension {
    /// The parsed field of the selected row.
    pub(super) fn selected_field(&self) -> Option<&hiewbie_plugin::Field> {
        let row = self.results.view.get(self.results.view_selected)?;
        row.field.as_ref()
    }

    pub(super) fn field(&self, path: &str) -> Option<&hiewbie_plugin::Field> {
        let mut fields = self
            .results
            .view
            .iter()
            .filter_map(|row| row.field.as_ref());
        fields.find(|field| field.path == path)
    }

    pub(super) fn selected_row(&self) -> usize {
        self.results.view_selected
    }

    pub(super) fn pixel_view(&self) -> Option<&PixelView> {
        self.pixels.as_deref()
    }
}

/// The values a module asks for before it runs, or the one that a function key
/// of its view asks for.
struct ArgumentForm {
    /// With only the argument to ask for, if a key asks.
    manifest: AnalysisManifest,
    fields: Vec<TextField>,
    active: usize,
    asked_by: Option<Action>,
    /// Full contributed command identity, or `None` for the F11 route.
    invocation: Option<String>,
    /// Stateful view opened by the command, if any.
    resident: Option<ResidentView>,
}

impl ArgumentForm {
    fn new(manifest: &AnalysisManifest, texts: &[String]) -> Self {
        Self {
            manifest: manifest.clone(),
            fields: texts
                .iter()
                .zip(&manifest.arguments)
                .map(|(text, argument)| match argument.kind {
                    ArgumentKind::File | ArgumentKind::LargeFile => {
                        TextField::prefilled_path(text).unwrap_or_else(|_| TextField::path())
                    }
                    _ => TextField::extension_argument(text),
                })
                .collect(),
            active: 0,
            asked_by: None,
            invocation: None,
            resident: None,
        }
    }

    /// The form for the argument that `action` asks for, with what the user
    /// entered last. `None` if the key asks for nothing.
    fn for_key(manifest: &AnalysisManifest, texts: &[String], action: &Action) -> Option<Self> {
        let text = texts.get(action.asks?)?;
        Some(Self {
            asked_by: Some(action.clone()),
            ..Self::new(&manifest.asking(action)?, std::slice::from_ref(text))
        })
    }

    fn for_command(
        manifest: &AnalysisManifest,
        texts: &[String],
        invocation: String,
        resident: Option<ResidentView>,
    ) -> Self {
        Self {
            invocation: Some(invocation),
            resident,
            ..Self::new(manifest, texts)
        }
    }

    fn texts(&self) -> Vec<String> {
        self.fields.iter().map(TextField::text).collect()
    }

    /// The field that takes typed and pasted text. A choice takes neither.
    fn text_field(&self) -> Option<&TextField> {
        let argument = &self.manifest.arguments[self.active];
        (argument.kind != ArgumentKind::Choice).then(|| &self.fields[self.active])
    }

    fn text_field_mut(&mut self) -> Option<&mut TextField> {
        let argument = &self.manifest.arguments[self.active];
        (argument.kind != ArgumentKind::Choice).then(|| &mut self.fields[self.active])
    }

    /// Where the active choice is in its list.
    fn chosen(&self) -> usize {
        let text = self.fields[self.active].text();
        let mut choices = self.manifest.arguments[self.active].choices.iter();
        choices.position(|choice| *choice == text).unwrap_or(0)
    }

    /// Left and Right go through the list. A letter goes to the next text
    /// that starts with it.
    fn choose(&mut self, key: KeyCode) -> bool {
        let choices = &self.manifest.arguments[self.active].choices;
        let (count, old) = (choices.len(), self.chosen());
        let new = match key {
            KeyCode::Left => (old + count - 1) % count,
            KeyCode::Right | KeyCode::Char(' ') => (old + 1) % count,
            KeyCode::Home => 0,
            KeyCode::End => count - 1,
            KeyCode::Char(letter) => {
                let starts = |index: &usize| {
                    let first = choices[*index].chars().next();
                    first.is_some_and(|first| first.eq_ignore_ascii_case(&letter))
                };
                let after = (1..=count).map(|step| (old + step) % count);
                match after.clone().find(starts) {
                    Some(index) => index,
                    None => return false,
                }
            }
            _ => return false,
        };
        self.fields[self.active] = TextField::extension_argument(&choices[new]);
        true
    }

    fn render(&self, frame: &mut Frame<'_>, body: Rect, error: Option<&str>) {
        let name = escaped_text(&self.manifest.name);
        let title = match &self.asked_by {
            Some(action) => format!("{name}: {}", action.description),
            None => format!("{name} needs values"),
        };
        frame.render_widget(Paragraph::new(title).style(PANEL), row(body, 0));
        for (index, (argument, field)) in
            self.manifest.arguments.iter().zip(&self.fields).enumerate()
        {
            let active = index == self.active;
            let line = row(body, 1 + index as u16);
            let style = if active { FOCUSED_ROW } else { PANEL };
            frame.render_widget(
                Paragraph::new(format!("{}:", argument.label)).style(style),
                line,
            );
            if line.width > ARGUMENT_COLUMN {
                let area = Rect::new(
                    line.x + ARGUMENT_COLUMN,
                    line.y,
                    line.width - ARGUMENT_COLUMN,
                    1,
                );
                if argument.kind == ArgumentKind::Choice {
                    let text = format!("< {} >", field.text());
                    frame.render_widget(Paragraph::new(text).style(style), area);
                } else {
                    field.render(frame, area, active, false);
                }
            }
        }
        let argument = &self.manifest.arguments[self.active];
        let hint = if argument.kind == ArgumentKind::Choice {
            let (number, count) = (self.chosen() + 1, argument.choices.len());
            format!("Left and Right choose a value, {number} of {count}")
        } else {
            format!("Enter {}", argument.kind.hint())
        };
        frame.render_widget(
            Paragraph::new(error.unwrap_or(&hint)).style(PANEL),
            row(body, (2 + self.fields.len()) as u16),
        );
    }
}

/// Where the fields of a form start: after the longest label and its colon.
const ARGUMENT_COLUMN: u16 = 26;

struct Results {
    manifest: AnalysisManifest,
    message: Option<String>,
    base: FileOffset,
    /// The revision the findings describe.
    revision: DocumentRevision,
    findings: Vec<Finding>,
    selected: usize,
    /// Rows of the module's own view. A report with a view opens on it, and
    /// Tab switches between the view and the findings.
    view: Vec<ViewRow>,
    viewing: bool,
    view_selected: usize,
    /// File navigation lists share the native directory presentation.
    image_index: bool,
    /// Characters of every view row scrolled off to the left.
    column: usize,
    /// The selected column of the view. In a row with linked parts it selects
    /// one, so that Up and Down stay in the same place of a map.
    view_column: usize,
    /// Characters of a view row that the last frame had room for.
    view_columns: usize,
    /// What the guest knows about the size of the view.
    size: ViewSize,
    /// Bytes the extension proposes. While present, the dialog asks for
    /// consent before it shows the findings.
    proposal: Option<ProposedEdit>,
    /// What the accepted row asks for, until the user answers.
    effect: Option<RowEffect>,
    /// Data derived from the input, until the user saves it somewhere.
    derived: Option<Vec<u8>>,
    /// The guest behind an interactive view, between its events.
    guest: Option<Box<Analysis>>,
    /// The keys of the manifest that do nothing in this view, and why.
    unavailable: Vec<(ActionKey, String)>,
    /// Generic finding actions shared with the browser presentation.
    finding_actions: ExtensionFindingActions,
}

/// The first linked row of a list that is a directory of the file's format,
/// which has HIEW's directory window. The module reads the format as
/// `reads=image` gives it, or knows it itself and shows its header on F8.
/// Its `capability=edit` is about the screens of F8 then.
fn first_index_link(manifest: &AnalysisManifest, report: &Report) -> Option<usize> {
    let screens = manifest.format_view().is_some();
    // A paged document directory need not claim the format on F8. Its
    // message describes the keys or the selected entry in the lower frame.
    if report.interactive
        && report.findings.is_empty()
        && report.edited.is_none()
        && hiewbie_plugin::document_directory(manifest, &report.view)
    {
        return report.view.iter().position(|row| row.link.is_some());
    }
    if !(screens || manifest.image && manifest.edits.is_none())
        || manifest.formats.is_empty()
        || manifest.view
        || !manifest.actions.is_empty()
        || report.interactive
        || report.edited.is_some()
        || report.derived.is_some()
        || !report.findings.is_empty()
        || report.view.iter().any(|row| {
            row.effect.is_some()
                || !row.parts.is_empty()
                || !row.styles.is_empty()
                || !matches!(
                    row.command,
                    None | Some(RowCommand::View(_) | RowCommand::MarkBlock)
                )
        })
    {
        return None;
    }
    report.view.iter().position(|row| row.link.is_some())
}

/// A module that failed or was canceled keeps its last view.
const VIEW_STOPPED: &str = "the view no longer takes keys";

/// A view event shows no progress panel before this, so that a quick redraw
/// does not flash one.
const EVENT_PROGRESS_DELAY: Duration = Duration::from_millis(150);

/// Columns Left and Right scroll a view row.
const VIEW_SCROLL: usize = 8;

/// Columns of the address before a view row.
const ADDRESS_COLUMNS: u16 = 9;

/// How much of a view with many rows fits into the dialog.
pub(super) fn view_size(area: Rect) -> ViewSize {
    // The frame with its margins, and the bar with the free rows around the list.
    let (frame, outside) = (8, 7);
    ViewSize {
        columns: view_dialog_width(area)
            .min(area.width)
            .saturating_sub(frame + ADDRESS_COLUMNS)
            .clamp(1, MAX_VIEW_ROW_CHARS as u16),
        rows: area.height.saturating_sub(1 + outside).max(1),
    }
}

/// An address column, a row of 120 characters, and the borders.
fn view_dialog_width(area: Rect) -> u16 {
    area.width.saturating_sub(2).clamp(66, 137)
}

/// Document and resident regions. On a narrow terminal the view is a window
/// over the document while it has the keys.
pub(super) fn resident_layout(area: Rect, focused: bool) -> (Option<Rect>, Option<Rect>) {
    if area.width >= 96 {
        let resident_width = (area.width / 3).clamp(34, 60);
        let editor_width = area.width.saturating_sub(resident_width + 1);
        return (
            Some(Rect {
                width: editor_width,
                ..area
            }),
            Some(Rect {
                x: area.x + editor_width + 1,
                width: resident_width,
                ..area
            }),
        );
    }
    (Some(area), focused.then_some(area))
}

/// The most rows that a message takes in a resident view.
const MAX_NOTE_ROWS: usize = 3;

/// The surface of a resident view over the document of a narrow screen: that of HIEW's
/// lists of 72 columns.
fn resident_window(area: Rect) -> Rect {
    let below_title = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(1),
    );
    popup(below_title, 76, area.height.saturating_sub(4))
}

fn resident_view_size(area: Rect, focused: bool) -> ViewSize {
    // A frame with a free column at each side, and the margin of a window.
    let (width, height) = match resident_layout(area, focused).1 {
        Some(pane) if pane.width < area.width => (pane.width, pane.height),
        _ => {
            let window = resident_window(area);
            (window.width.saturating_sub(4), window.height)
        }
    };
    ViewSize {
        columns: width
            .saturating_sub(4 + ADDRESS_COLUMNS)
            .clamp(1, MAX_VIEW_ROW_CHARS as u16),
        rows: height.saturating_sub(4).max(1),
    }
}

/// Bytes of the first change shown in the consent view.
const PREVIEW_BYTES: usize = 8;

impl Results {
    /// The review of bytes that the reply to a key of a pixels view
    /// proposes, with what the module said about them.
    fn review(
        manifest: AnalysisManifest,
        revision: DocumentRevision,
        proposal: ProposedEdit,
        message: Option<String>,
    ) -> Self {
        Self {
            manifest,
            message,
            base: FileOffset::new(0),
            revision,
            findings: Vec::new(),
            selected: 0,
            view: Vec::new(),
            viewing: false,
            view_selected: 0,
            image_index: false,
            column: 0,
            view_column: 0,
            view_columns: 0,
            size: ViewSize::default(),
            proposal: Some(proposal),
            effect: None,
            derived: None,
            guest: None,
            unavailable: Vec::new(),
            finding_actions: ExtensionFindingActions {
                marked: false,
                kept: false,
                can_mark: false,
                can_keep: false,
            },
        }
    }

    fn target(&self, finding: &Finding) -> FileOffset {
        // Findings lie inside the analyzed input, which lies inside the file.
        FileOffset::new(self.base.get() + finding.offset)
    }

    /// The file range of a view row, if it has one.
    fn view_range(&self, row: &ViewRow) -> Option<FileRange> {
        row.link.map(|link| self.range(link))
    }

    /// Linked rows and parts lie inside the analyzed input, like findings.
    fn range(&self, (offset, len): (u64, u64)) -> FileRange {
        FileRange {
            offset: FileOffset::new(self.base.get() + offset),
            len,
        }
    }

    /// Show the report of a view event and keep the guest for the next one.
    fn redraw(&mut self, report: Report, guest: Box<Analysis>) {
        self.image_index = first_index_link(&self.manifest, &report).is_some();
        self.finding_actions = self
            .finding_actions
            .with_findings(!report.findings.is_empty());
        self.guest = report.interactive.then_some(guest);
        self.unavailable = report.unavailable;
        self.message = report.message;
        self.derived = report.derived;
        self.findings = report.findings;
        self.view_selected = field_row(&self.view, self.view_selected, &report.view, None);
        self.view = report.view;
        self.viewing = !self.view.is_empty();
        self.selected = self.selected.min(self.findings.len().saturating_sub(1));
    }

    /// Size and kind of the derived data.
    fn derived_summary(&self) -> Option<String> {
        let derived = self.derived.as_ref()?;
        let kind = match self.manifest.output? {
            OutputKind::Text => "bytes of text",
            OutputKind::Bytes => "bytes",
        };
        Some(format!("{} {kind}", derived.len()))
    }

    fn len(&self) -> usize {
        if self.viewing {
            self.view.len()
        } else {
            self.findings.len()
        }
    }

    /// The selected row of the list on screen.
    fn selection(&mut self) -> &mut usize {
        if self.viewing {
            &mut self.view_selected
        } else {
            &mut self.selected
        }
    }

    /// The function keys of the module, while its view is on the screen.
    fn keys(&self) -> Vec<NamedKey> {
        if !self.viewing || self.proposal.is_some() {
            return Vec::new();
        }
        let gone = self
            .guest
            .is_none()
            .then_some("The view no longer takes keys");
        let reason = |key| {
            let mut reasons = self.unavailable.iter();
            gone.or_else(|| Some(reasons.find(|(other, _)| *other == key)?.1.as_str()))
        };
        self.manifest
            .actions
            .iter()
            .map(|action| NamedKey {
                key: KeyEvent::new(
                    KeyCode::F(action.key.slot()),
                    match action.key.layer() {
                        KeyLayer::Plain => KeyModifiers::NONE,
                        KeyLayer::Shift => KeyModifiers::SHIFT,
                        KeyLayer::Ctrl => KeyModifiers::CONTROL,
                        KeyLayer::Alt => KeyModifiers::ALT,
                    },
                ),
                label: action.label.clone(),
                description: reason(action.key).unwrap_or(&action.description).to_owned(),
                available: reason(action.key).is_none(),
            })
            .collect()
    }

    /// Pass a key on the selected row to the guest, if it takes events.
    fn event(&mut self, key: ViewKey) -> Option<PendingRun> {
        let mut analysis = self.guest.take()?;
        analysis.set_view(self.size);
        let event = ViewEvent {
            row: self.view_selected,
            column: self.selected_column(),
            key,
        };
        analysis.event(event).then(|| PendingRun {
            analysis,
            revision: self.revision.clone(),
            source: None,
            resident: None,
            outside: Outside::default(),
            spent: Duration::ZERO,
            news: News::default(),
        })
    }

    /// The selected linked part of the selected view row.
    fn selected_part(&self) -> Option<&LinkedPart> {
        let row = self.view.get(self.view_selected)?;
        row.part_at(self.view_column).map(|part| &row.parts[part])
    }

    /// The selected column of the selected view row: the start of a linked
    /// part, or where the mouse was.
    fn selected_column(&self) -> usize {
        match (self.selected_part(), self.view.get(self.view_selected)) {
            (Some(part), _) => part.start,
            (None, Some(row)) => self.view_column.min(row.text.chars().count()),
            (None, None) => 0,
        }
    }

    /// Select the next linked part of the row, or the one before it. A part
    /// wider than the view scrolls to its end first. Returns false if the row
    /// has no parts.
    fn step_part(&mut self, forward: bool) -> bool {
        if let Some(part) = self.selected_part()
            && self.view_columns > 0
        {
            let last = (part.start + part.len).saturating_sub(self.view_columns);
            if forward && self.column < last {
                self.column = (self.column + VIEW_SCROLL).min(last);
                return true;
            }
            if !forward && self.column > part.start {
                self.column = self.column.saturating_sub(VIEW_SCROLL).max(part.start);
                return true;
            }
        }
        let Some(row) = self.view.get(self.view_selected) else {
            return false;
        };
        let Some(part) = row.part_at(self.view_column) else {
            return false;
        };
        let part = if forward {
            (part + 1).min(row.parts.len() - 1)
        } else {
            part.saturating_sub(1)
        };
        self.view_column = row.parts[part].start;
        true
    }

    /// Scroll sideways until the selected part is inside `columns`, or fills
    /// them if it is wider.
    fn show_part(&mut self, columns: usize) {
        self.view_columns = columns;
        if let Some(part) = self.selected_part() {
            let (start, last) = (part.start, (part.start + part.len).saturating_sub(columns));
            self.column = self.column.clamp(start.min(last), start.max(last));
        }
    }

    fn widest_view_row(&self) -> usize {
        self.view
            .iter()
            .map(|row| row.text.chars().count())
            .max()
            .unwrap_or(0)
    }

    /// What the selected row does beyond going to its address.
    fn row_action(&self) -> Option<&'static str> {
        let row = self.view.get(self.view_selected)?;
        row.command
            .map(RowCommand::description)
            .or_else(|| row.effect.as_ref().map(RowEffect::description))
    }
}

impl ExtensionPicker {
    #[cfg(test)]
    pub(super) fn selected_row(&self) -> usize {
        self.selected
    }

    pub(super) fn clear_pointer(&mut self) {
        self.pointer = ListPointer::default();
    }

    /// Select a row of the list the pointer covers: findings when results
    /// are open, otherwise the catalog.
    fn select(&mut self, index: usize) {
        match &mut self.results {
            Some(results) => *results.selection() = index,
            None => self.selected = index,
        }
    }

    /// Select what the pointer is on in a view row. `column` counts from the
    /// left edge of the list.
    fn select_column(&mut self, column: u16) {
        if let Some(results) = self.results.as_mut().filter(|results| results.viewing) {
            let shown = usize::from(column.saturating_sub(ADDRESS_COLUMNS));
            results.view_column = results.column + shown;
        }
    }

    /// What the accepted row waits for an answer about.
    fn effect(&self) -> Option<&RowEffect> {
        self.results.as_ref()?.effect.as_ref()
    }

    /// The function keys of the module whose view has the focus.
    fn named_keys(&self) -> Vec<NamedKey> {
        let covered = self.path.is_some()
            || self.form.is_some()
            || self.question.is_some()
            || self.effect().is_some();
        match &self.results {
            Some(results) if !covered => results.keys(),
            _ => Vec::new(),
        }
    }

    pub(super) fn render_functions(&self, frame: &mut Frame<'_>, area: Rect, held: KeyModifiers) {
        let named = if self.help.is_some() {
            Vec::new()
        } else if let Some(dialog) = self.hem.as_deref() {
            super::hem::named_keys(dialog)
        } else {
            self.named_keys()
        };
        let functions = self.functions();
        // HIEW's module list and its Info show twelve slots on a wide
        // console, with F11 Hem in the list.
        let bar = if self.hem.is_some() || (self.help.is_none() && self.lists_catalog()) {
            modal_keys::Bar::TwelveSlots
        } else if self.results.as_ref().is_some_and(|r| r.image_index) {
            modal_keys::Bar::Wide
        } else {
            modal_keys::Bar::Compact
        };
        modal_keys::render_named(frame, area, &functions, &named, bar, held);
    }

    pub(super) fn functions(&self) -> Vec<Binding<ExtensionAction>> {
        // A HEM dialog lists its own keys; the catalog's do not apply.
        if self.help.is_some() || self.hem.is_some() || self.native.is_some() {
            Vec::new()
        } else if let Some(path) = &self.path {
            if path.browsing_history() {
                Vec::new()
            } else if self.results.is_some() {
                PATH_KEYS.to_vec()
            } else {
                HELP_KEYS.to_vec()
            }
        } else if self.form.is_some() {
            HELP_KEYS.to_vec()
        } else if self.question.is_some() {
            REQUEST_KEYS.to_vec()
        } else if self.effect().is_some() {
            HELP_KEYS.to_vec()
        } else if let Some(results) = &self.results {
            if results.proposal.is_some() {
                REVIEW_KEYS.to_vec()
            } else {
                let mut keys = vec![Binding::help_key(ExtensionAction::Help)];
                if results.derived.is_some() {
                    keys.push(SAVE_KEY);
                }
                if results.finding_actions.can_mark {
                    keys.push(if results.finding_actions.marked {
                        CLEAR_MARKS_KEY
                    } else {
                        MARK_KEY
                    });
                }
                if results.finding_actions.can_keep {
                    keys.push(if results.finding_actions.kept {
                        REMOVE_KEPT_KEY
                    } else {
                        KEEP_KEY
                    });
                }
                if self.format {
                    keys.push(HEADER_KEY);
                }
                keys
            }
        } else if let Some(info) = &self.info {
            info.keys()
        } else {
            catalog::list_keys(&self.list)
        }
    }

    /// The extension that Help is about: the one whose form or results are
    /// shown, or the selected one.
    fn described<'a>(&'a self, catalog: &'a Catalog) -> Option<&'a AnalysisManifest> {
        if self.path.is_some() {
            return None;
        }
        let form = self.form.as_ref().map(|form| &form.manifest);
        let results = self.results.as_ref().map(|results| &results.manifest);
        form.or(results)
            .or_else(|| match catalog.entry(self.list.catalog?)? {
                Entry::Analysis(manifest) => Some(manifest),
                Entry::Operation { .. } | Entry::Keys { .. } => None,
            })
    }

    /// Whether the plain list shows, in HIEW's window: no results, prompt,
    /// form or question covers it.
    fn lists_catalog(&self) -> bool {
        self.results.is_none()
            && self.path.is_none()
            && self.form.is_none()
            && self.question.is_none()
            && self.native.is_none()
    }

    /// The manifest of the run that waits for a decision.
    fn running<'a>(&'a self, catalog: &'a Catalog) -> Option<&'a AnalysisManifest> {
        let source = self.question.as_ref()?.source.as_ref();
        source
            .map(|source| &source.manifest)
            .or_else(|| self.described(catalog))
    }

    pub(super) fn caret_mode(&self) -> CaretMode {
        let form = self.form.as_deref();
        self.path
            .as_ref()
            .or(form.and_then(ArgumentForm::text_field))
            .map_or(CaretMode::Overwrite, TextField::caret_mode)
    }

    pub(super) fn paste_limit(&self) -> Option<usize> {
        let form = self.form.as_deref();
        self.path
            .as_ref()
            .or(form.and_then(ArgumentForm::text_field))
            .filter(|field| self.help.is_none() && !field.browsing_history())
            .map(TextField::limit)
    }

    pub(super) fn paste(&mut self, data: Result<&str, &'static str>) {
        let form = self.form.as_deref_mut();
        if let Some(field) = self
            .path
            .as_mut()
            .or(form.and_then(ArgumentForm::text_field_mut))
            && self.help.is_none()
            && !field.browsing_history()
        {
            self.error = field.paste(data).err().map(str::to_owned);
        }
    }

    /// The question that waits for an answer, and the answers it takes. Without
    /// them it is an ordinary one, whose Yes stages an edit.
    fn asked(&self, catalog: &Catalog) -> Option<(Vec<String>, Option<&'static str>)> {
        let error = self.error.clone();
        if let Some(question) = self.question.as_ref().and_then(|run| run.question()) {
            let name = self
                .running(catalog)
                .map_or("The extension", |manifest| manifest.name.as_str());
            let mut lines = vec![format!("{} {}", escaped_text(name), wish(question))];
            lines.extend(question_lines(question));
            lines.extend(error);
            return Some((lines, Some(YES_OR_NO)));
        }
        let results = self.results.as_ref()?;
        let name = escaped_text(&results.manifest.name);
        if let Some(effect) = &results.effect {
            let (wish, answers) = match effect {
                RowEffect::OpenLink(_) => ("wants to open a link", "(Y)es, (N)o or '*' = copy ?"),
                RowEffect::SetModified(_) => ("wants to change the time of the file", YES_OR_NO),
            };
            let mut lines = vec![format!("{name} {wish}")];
            lines.extend(effect_lines(effect));
            lines.extend(error);
            return Some((lines, Some(answers)));
        }
        let proposal = results.proposal.as_ref()?;
        let mut lines = vec![
            format!("{name} proposes changes"),
            proposal.summary(),
            proposal.preview(PREVIEW_BYTES),
        ];
        lines.extend(results.message.as_deref().map(escaped_text));
        lines.extend(proposal.movement());
        lines.extend(error);
        lines.push("Apply the changes".into());
        Some((lines, None))
    }

    pub(super) fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        entries: &Entries<'_>,
        load_history: &History<String>,
        save_history: &History<String>,
    ) {
        let catalog = entries.catalog;
        if let Some(dialog) = &self.hem {
            self.pointer.frame(Rect::default(), 0, 0, Rect::default());
            super::hem::render(frame, area, dialog, self.error.as_deref());
            return;
        }
        if let Some(invocation) = &self.native {
            let close = invocation.render(frame, area);
            self.pointer.frame(Rect::default(), 0, 0, close);
            return;
        }
        if self.lists_catalog() {
            catalog::render(self, frame, area, entries);
            return;
        }
        // The path of a file to save covers what it was opened from.
        if self.path.is_none()
            && self.form.is_none()
            && let Some((lines, answers)) = self.asked(catalog)
        {
            let lines = lines.iter().map(String::as_str).collect::<Vec<_>>();
            let close = match answers {
                Some(answers) => render::render_answers(frame, area, &lines, answers),
                None => render::render_plain_question(frame, area, &lines),
            };
            self.pointer.frame(Rect::default(), 0, 0, close);
            return;
        }
        if self.path.is_some() {
            // The prompt stands over the list that it was opened from.
            if self.results.is_some() {
                self.render_results(frame, area);
            } else {
                // The prompt has the error.
                let error = self.error.take();
                catalog::render(self, frame, area, entries);
                self.error = error;
            }
            self.render_path(frame, area, load_history, save_history);
            return;
        }
        if let Some(form) = &self.form {
            let title = Line::from(" Extensions ").centered();
            let surface = render::two_title_dialog(frame, area, 66, 10, title, Line::default());
            let body = surface.content.inner(Margin::new(1, 0));
            self.pointer.frame(Rect::default(), 0, 0, surface.close);
            form.render(frame, body, self.error.as_deref());
            return;
        }
        self.render_results(frame, area);
    }

    /// The prompt for the path of an extension to load or of a file to save.
    fn render_path(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        load_history: &History<String>,
        save_history: &History<String>,
    ) {
        let Some(path) = &self.path else {
            return;
        };
        let saving = self.results.as_ref();
        let copies =
            saving.is_some_and(|results| results.manifest.output == Some(OutputKind::Text));
        let keys = if copies {
            " '*' = save to clipboard "
        } else {
            ""
        };
        let title = Line::from(" Extensions ").centered();
        let keys = Line::from(keys).centered();
        let surface = render::two_title_dialog(frame, area, 66, 6, title, keys);
        let body = surface.content.inner(Margin::new(1, 0));
        self.pointer.frame(Rect::default(), 0, 0, surface.close);
        let hint = match saving.and_then(|results| results.derived_summary()) {
            Some(summary) => format!("A new file with {summary}"),
            None => "A binary .hxe extension".into(),
        };
        let history = if saving.is_some() {
            save_history
        } else {
            load_history
        };
        let field = row(body, 0);
        frame.render_widget(Paragraph::new("Path: ").style(PANEL), field);
        if field.width > 6 {
            path.render(
                frame,
                Rect::new(field.x + 6, field.y, field.width - 6, 1),
                true,
                true,
            );
        }
        frame.render_widget(
            Paragraph::new(self.error.as_deref().unwrap_or(&hint)).style(PANEL),
            row(body, 1),
        );
        path.render_history(frame, area, history);
    }

    fn render_results(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let error = self.error.as_deref().filter(|_| self.path.is_none());
        let Some(results) = &mut self.results else {
            return;
        };
        if results.viewing && results.image_index {
            render_index(frame, area, results, error, &mut self.pointer);
            return;
        }
        let window = results_window(area, results.viewing);
        let position = match results.len() {
            0 => String::new(),
            count => format!("{}/{count}", *results.selection() + 1),
        };
        let output = results
            .derived_summary()
            .filter(|_| !results.viewing)
            .map_or_else(String::new, |derived| format!("Output: {derived}"));
        let other = if results.viewing && !results.findings.is_empty() {
            "'Tab' = findings"
        } else if !results.viewing && !results.view.is_empty() {
            "'Tab' = view"
        } else {
            ""
        };
        let action = results
            .row_action()
            .filter(|_| results.viewing)
            .map_or_else(String::new, |action| format!("Enter {action}"));
        let (state, mut note) = window.state([position, output, other.to_owned(), action]);
        let name = escaped_text(&results.manifest.name);
        let title = if results.viewing {
            Line::from(format!(" {name} ")).centered()
        } else {
            finding_columns(&window)
        };
        let surface = window.render(frame, title, Line::from(state).centered());
        let body = surface.content;
        if results.viewing {
            results.show_part(usize::from(body.width.saturating_sub(ADDRESS_COLUMNS)));
        }
        let height = usize::from(body.height);
        let (selected, count) = (*results.selection(), results.len());
        let first = first_row(selected, height);
        self.pointer.frame(body, first, count, surface.close);
        for index in (first..count).take(height) {
            let chosen = index == selected;
            let line = if results.viewing {
                let part = chosen.then_some(results.view_column);
                let view_row = &results.view[index];
                view_line(results.base, view_row, results.column, part)
            } else {
                finding_line(results.base, &results.findings[index], !chosen)
            };
            render_result_row(frame, body, index - first, line, row_style(chosen));
        }
        let summary = match (&results.message, count) {
            (Some(message), _) => escaped_text(message),
            (None, _) if results.viewing => name,
            (None, 0) if results.derived.is_some() => name,
            (None, 0) => format!("{name}: no findings"),
            (None, 1) => format!("{name}: 1 finding"),
            (None, count) => format!("{name}: {count} findings"),
        };
        note.insert(0, error.map_or(summary, escaped_text));
        window.note(frame, &note.join(" | "));
    }
}

/// The list of a module that has HIEW's directory window.
fn render_index(
    frame: &mut Frame<'_>,
    area: Rect,
    results: &mut Results,
    error: Option<&str>,
    pointer: &mut ListPointer,
) {
    let document = results.manifest.formats.is_empty();
    let footer = if let Some(error) = error {
        format!(" {} ", escaped_text(error))
    } else if document && let Some(message) = &results.message {
        format!(" {} ", escaped_text(message))
    } else {
        let position = format!("{}/{}", results.view_selected + 1, results.view.len());
        match results.row_action() {
            Some(action) => format!(" {position}   Enter {action} "),
            None => format!(" {position} "),
        }
    };
    let title = if document {
        format!(
            " {}  {}/{} ",
            escaped_text(&results.manifest.name),
            results.view_selected + 1,
            results.view.len()
        )
    } else {
        let name = results.message.as_deref().unwrap_or(&results.manifest.name);
        format!(" {} ", escaped_text(name))
    };
    let height = area.height.saturating_sub(4);
    let (width, height) = if document {
        (
            view_dialog_width(area).max(76),
            height.min((results.view.len() as u16).saturating_add(4)),
        )
    } else {
        (76, height)
    };
    let surface = render::centered_table(frame, area, width, height, title.into(), footer.into());
    let body = surface.content;
    results.show_part(usize::from(body.width.saturating_sub(ADDRESS_COLUMNS)));
    let height = usize::from(body.height);
    let first = first_row(results.view_selected, height);
    pointer.frame(body, first, results.view.len(), surface.close);
    for (index, view_row) in results.view.iter().enumerate().skip(first).take(height) {
        let chosen = index == results.view_selected;
        let line = view_line(
            results.base,
            view_row,
            results.column,
            chosen.then_some(results.view_column),
        );
        frame.render_widget(
            Paragraph::new(line).style(row_style(chosen)),
            row(body, (index - first) as u16),
        );
    }
}

/// The list of the results, and of what a running analysis showed so far.
fn results_window(area: Rect, viewing: bool) -> ListWindow {
    let width = if viewing {
        view_dialog_width(area)
    } else {
        text_width(area)
    };
    ListWindow::new(area, width, 1)
}

/// The names over the columns of `finding_line`.
fn finding_columns(window: &ListWindow) -> Line<'static> {
    window
        .columns(&[(1, "Offset"), (10, "Size"), (16, "Finding")])
        .into()
}

/// Draws a row with its own colors. HIEW's sign in the margin marks a row that
/// is wider than the list.
fn render_result_row(frame: &mut Frame<'_>, body: Rect, y: usize, line: Line<'_>, style: Style) {
    let area = row(body, y as u16);
    let wide = line.width() > usize::from(body.width);
    frame.render_widget(Paragraph::new(line).style(style), area);
    if wide {
        frame.render_widget(
            Paragraph::new(CLIPPED).style(HEADER),
            Rect::new(area.right(), area.y, 1, 1),
        );
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn render_resident_extension(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let layout = self.profile_layout;
        let Some(resident) = &mut self.extension_resident else {
            return;
        };
        let message = resident.results.message.as_deref().map(escaped_text);
        let said = match (&resident.stopped, &resident.pixels) {
            (Some(stopped), _) => stopped.clone(),
            (None, Some(pixels)) => match (&pixels.notice, message) {
                (Some(notice), _) => notice.clone(),
                (None, Some(message)) => message,
                (None, None) => pixels.size_line(),
            },
            (None, None) => {
                message.unwrap_or_else(|| format!("{} rows", resident.results.view.len()))
            }
        };
        let width = area.width.min(resident_window(area).width.max(1));
        let room = usize::from(width.saturating_sub(6));
        // A text that the border has no room for takes the last rows.
        let mut note = Vec::new();
        let state = if said.chars().count() > room {
            note = fitted_lines(&said, room, MAX_NOTE_ROWS);
            format!("{} rows", resident.results.view.len())
        } else {
            said
        };
        let state = format!(" {state} ");
        // HIEW puts such a hint into the border: '*' = save to clipboard.
        let key = if resident.focused { "" } else { "'Tab' = " };
        let title = format!(" {key}{} ", escaped_text(&resident.view.name));
        let title = Line::from(title).centered();
        let state = Line::from(state).centered();
        let bar = row(area, area.height.saturating_sub(1));
        resident.window = area.width == frame.area().width;
        let (body, close) = if resident.window {
            let surface = list_surface_layout(frame, area, resident_window(area), title, state);
            (surface.content, surface.close)
        } else {
            let pane = Rect::new(
                area.x,
                area.y.saturating_add(1),
                area.width,
                area.height.saturating_sub(2),
            );
            frame.render_widget(Clear, area);
            frame.render_widget(Block::new().style(PANEL), row(area, 0));
            let block = Block::bordered()
                .border_type(BorderType::Double)
                .title(title)
                .title_bottom(state)
                .style(HEADER);
            let inner = block.inner(pane).inner(Margin::new(1, 0));
            frame.render_widget(block, pane);
            (inner, Rect::default())
        };
        if resident.focused || !resident.window {
            let keys: &[Binding<ExtensionAction>] = if resident.focused {
                &[Binding::help_key(ExtensionAction::Help)]
            } else {
                &[]
            };
            modal_keys::render(frame, bar, keys, Bar::Wide);
        }
        let notes = (note.len() as u16).min(body.height.saturating_sub(2));
        for (line, text) in note.into_iter().take(notes.into()).enumerate() {
            let place = row(body, body.height - notes + line as u16);
            frame.render_widget(Paragraph::new(text).style(HEADER), place);
        }
        let body = Rect {
            height: body.height - notes,
            ..body
        };
        if body.is_empty() {
            resident.pointer = ListPointer::default();
            return;
        }
        if let Some(pixels) = &mut resident.pixels {
            // The cells, and one line with the selected cell and its bytes.
            let cells = Rect {
                height: body.height.saturating_sub(1),
                ..body
            };
            pixels.render(frame, cells);
            let (first, count) = pixels.lines();
            resident.pointer.frame(cells, first, count, close);
            let cell = row(body, body.height - 1);
            frame.render_widget(Paragraph::new(pixels.cell_line()).style(HEADER), cell);
        } else {
            resident
                .results
                .show_part(usize::from(body.width.saturating_sub(ADDRESS_COLUMNS)));
            let visible = usize::from(body.height);
            let first = resident
                .results
                .view_selected
                .saturating_sub(visible.saturating_sub(1));
            let count = resident.results.view.len();
            resident.pointer.frame(body, first, count, close);
            let rows = resident.results.view.iter().enumerate();
            for (index, view_row) in rows.skip(first).take(visible) {
                let selected = index == resident.results.view_selected;
                let style = match (selected, resident.focused) {
                    (true, true) => FOCUSED_ROW,
                    // The editor has the keys: only a trace of the selection.
                    (true, false) => HEADER.fg(Color::White),
                    (false, _) => ROW,
                };
                let line = view_line(
                    resident.results.base,
                    view_row,
                    resident.results.column,
                    selected.then_some(resident.results.view_column),
                );
                let place = row(body, (index - first) as u16);
                frame.render_widget(Paragraph::new(line).style(style), place);
            }
        }
        if let Some(help) = &mut resident.help {
            help.render(frame, frame.area(), layout);
        }
    }

    /// F1 in a resident view: what the module says about itself.
    fn resident_help(resident: &ResidentExtension) -> Help {
        let manifest = &resident.results.manifest;
        let heading = format!("{} {}", manifest.name, manifest.version);
        Help::new(HelpTopic::ResidentView).with_notes(heading, &manifest.help)
    }

    pub(super) fn extension_key(&mut self, mut picker: ExtensionPicker, key: KeyEvent) -> UiAction {
        let Some(key) = Help::route_key(&mut picker.help, key) else {
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        };
        if picker.hem.is_some() {
            self.dialog = Some(Dialog::Extensions(picker));
            return self.hem_key(key).unwrap_or(UiAction::Continue);
        }
        if picker.native.is_some() {
            self.native_key(&mut picker, key);
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        }
        if picker.lists_catalog() {
            self.refresh_catalog_state(&mut picker);
        }
        if picker.info.is_some() && !self.info_key(&mut picker, key) {
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        }
        let saving = picker.results.is_some();
        let history = if saving {
            &self.extension_output_history
        } else {
            &self.extension_path_history
        };
        if let Some(path) = &mut picker.path
            && path.history_key(key, history)
        {
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        }
        let named = picker.named_keys();
        if let Some(index) = named.iter().position(|named| named.key == key) {
            if let Some(results) = &mut picker.results {
                let action = &results.manifest.actions[index];
                if named[index].available {
                    let texts = self.argument_texts(&results.manifest);
                    picker.error = None;
                    picker.form =
                        ArgumentForm::for_key(&results.manifest, &texts, action).map(Box::new);
                    if picker.form.is_none() {
                        let key = ViewKey::Action(action.key);
                        picker.pending = results.event(key).map(Box::new);
                    }
                } else {
                    picker.error = Some(named[index].description.clone());
                }
            }
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        }
        let functions = picker.functions();
        if let Some(Err(reason)) = modal_keys::action(&functions, key) {
            picker.error = Some(reason.into());
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        }
        if let Some(Ok(action)) = modal_keys::action(&functions, key) {
            match action {
                ExtensionAction::Help => {
                    let topic = if picker.path.is_some() || picker.form.is_some() {
                        HelpTopic::StringInput
                    } else {
                        HelpTopic::Extensions
                    };
                    let mut help = Help::new(topic)
                        .with_bindings(&functions)
                        .with_named_keys(picker.named_keys());
                    if let Some(manifest) = picker.described(&self.extensions) {
                        let heading = format!("{} {}", manifest.name, manifest.version);
                        help = help.with_notes(heading, &manifest.help);
                    }
                    picker.help = Some(help);
                }
                ExtensionAction::Load | ExtensionAction::Save => {
                    picker.path = Some(TextField::path());
                    picker.error = None;
                }
                ExtensionAction::Append => {
                    let path = picker.path.as_ref().map(TextField::text);
                    return self.output_path(picker, path.unwrap_or_default(), true);
                }
                ExtensionAction::Rescan => {
                    let current = self.selected_catalog_row(&picker);
                    self.rescan_extensions();
                    if let Some(row) = current {
                        self.select_catalog_row(&mut picker, row);
                    }
                    picker.error = Some(
                        self.letter_problem()
                            .unwrap_or_else(|| self.discovery_summary()),
                    );
                }
                ExtensionAction::Run => {
                    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
                    return self.extension_key(picker, enter);
                }
                ExtensionAction::Hidden => {
                    self.toggle_hidden_entries(&mut picker);
                    picker.error = None;
                }
                // A HEM module that has not registered in this session loads
                // for Info first, after the grant a run needs.
                ExtensionAction::Info => match self.selected_catalog_row(&picker) {
                    Some(Row::Hem(index)) => match self.info_hem(index) {
                        Ok(Some(dialog)) => {
                            picker.hem = Some(Box::new(dialog));
                            picker.error = None;
                        }
                        Ok(None) => {
                            picker.info = Some(Box::new(self.catalog_info(Row::Hem(index))));
                        }
                        Err(error) => {
                            let mut info = self.catalog_info(Row::Hem(index));
                            info.note = Some(error);
                            picker.info = Some(Box::new(info));
                        }
                    },
                    Some(row) => picker.info = Some(Box::new(self.catalog_info(row))),
                    None => picker.error = Some("No entry is selected".into()),
                },
                ExtensionAction::LoadSelected => {
                    picker.error = Some(match self.load_catalog_row(&mut picker) {
                        Ok(message) | Err(message) => message,
                    });
                }
                ExtensionAction::Allow
                | ExtensionAction::Deny
                | ExtensionAction::Always
                | ExtensionAction::Never
                    if picker.question.is_some() =>
                {
                    self.decide_question(&mut picker, action);
                }
                ExtensionAction::Allow
                | ExtensionAction::Deny
                | ExtensionAction::Always
                | ExtensionAction::Never => {
                    if let Some(results) = &mut picker.results
                        && let Some(proposal) = results.proposal.take()
                    {
                        let decision =
                            if matches!(action, ExtensionAction::Allow | ExtensionAction::Always) {
                                Decision::Allow
                            } else {
                                Decision::Deny
                            };
                        let manifest = results.manifest.clone();
                        let recorded =
                            if matches!(action, ExtensionAction::Always | ExtensionAction::Never) {
                                self.save_decision(&manifest, Permission::Edits, decision)
                                    .map(|()| (" always", "; F8 in F6 Info forgets"))
                            } else {
                                self.extension_grants
                                    .set(&manifest, Permission::Edits, decision)
                                    .map(|()| ("", " until unload"))
                                    .map_err(|error| error.to_string())
                            };
                        match recorded {
                            Err(error) => {
                                results.proposal = Some(proposal);
                                picker.error = Some(error);
                            }
                            Ok((_, scope)) if picker.cells && decision == Decision::Deny => {
                                self.discard_cells(format!(
                                    "Changes discarded; edits denied{scope}"
                                ));
                                return UiAction::Continue;
                            }
                            Ok((always, _)) if picker.cells => {
                                let scope = if always.is_empty() {
                                    " allowed until unload"
                                } else {
                                    " always allowed"
                                };
                                self.apply_cells(
                                    &proposal,
                                    &format!("; {} edits{scope}", manifest.name),
                                );
                                return UiAction::Continue;
                            }
                            Ok((_, scope)) if decision == Decision::Deny => {
                                picker.error =
                                    Some(format!("Changes discarded; edits denied{scope}"));
                            }
                            Ok((always, _)) => match self
                                .stage_edit(|editor| editor.apply_extension_edit(&proposal))
                            {
                                Ok(()) => {
                                    let scope = if always.is_empty() {
                                        " allowed until unload"
                                    } else {
                                        " always allowed"
                                    };
                                    self.notice(format!(
                                        "{}; {} edits{scope}",
                                        proposal.staged(),
                                        manifest.name
                                    ));
                                    return UiAction::Continue;
                                }
                                Err(error) => picker.error = Some(error),
                            },
                        }
                    }
                }
                ExtensionAction::Header => {
                    self.open_analysis(AnalysisPage::Overview);
                    return UiAction::Continue;
                }
                ExtensionAction::Follow => {
                    picker.error = Some(match picker.list.catalog {
                        Some(index) => self.toggle_extension_follow(index),
                        None => "Only analysis extensions can follow the cursor".into(),
                    });
                }
                ExtensionAction::Forget => {
                    if let Some(info) = &mut picker.info {
                        info.confirming = true;
                        info.note = None;
                    }
                }
                ExtensionAction::Mark => {
                    if let Some(results) = &picker.results {
                        let owner = results.manifest.id.as_str();
                        picker.error = if !results.finding_actions.can_mark {
                            Some("This report has no findings to mark".into())
                        } else if results.finding_actions.marked {
                            self.editor.clear_extension_marks(Some(owner));
                            Some("Marks cleared".into())
                        } else {
                            match self.editor.set_extension_marks(
                                owner,
                                results.revision.clone(),
                                hiewbie_plugin::marks(results.base, &results.findings),
                            ) {
                                Ok(()) => Some(format!(
                                    "Marked {} findings until the document changes; F3 clears",
                                    results.findings.len()
                                )),
                                Err(error) => Some(error.to_string()),
                            }
                        };
                        if let Some(results) = &mut picker.results {
                            results.finding_actions = self.editor.extension_finding_actions(
                                &results.manifest.id,
                                !results.findings.is_empty(),
                            );
                        }
                    }
                }
                ExtensionAction::Keep => {
                    if let Some(results) = &picker.results {
                        let kept = if results.finding_actions.can_keep {
                            self.editor.toggle_extension_findings(
                                &results.manifest.id,
                                results.revision.clone(),
                                hiewbie_plugin::marks(results.base, &results.findings),
                            )
                        } else {
                            Err(hiewbie_core::Error::Unavailable(
                                "This report has no findings to keep",
                            ))
                        };
                        picker.error = Some(match kept {
                            Ok(kept) => {
                                self.annotation_visit.dirty |= kept.changed();
                                kept.summary()
                            }
                            Err(error) => error.to_string(),
                        });
                        if let Some(results) = &mut picker.results {
                            results.finding_actions = self.editor.extension_finding_actions(
                                &results.manifest.id,
                                !results.findings.is_empty(),
                            );
                        }
                    }
                }
                ExtensionAction::Unload => {
                    picker.error = Some(match self.unload_catalog_row(&picker) {
                        Ok(message) | Err(message) => message,
                    });
                }
            }
            self.dialog = Some(Dialog::Extensions(picker));
            return UiAction::Continue;
        }
        if let Some(path) = &mut picker.path {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) => {
                    picker.path = None;
                    picker.error = None;
                }
                (KeyCode::Enter, KeyModifiers::NONE) if saving => {
                    let path = path.text();
                    return self.output_path(picker, path, false);
                }
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    let text = path.text();
                    let file = Path::new(&text);
                    let entry = if crate::native_plugin::is_library(file) {
                        self.register_native(file)
                    } else {
                        self.load_extension(file).map(Row::Catalog)
                    };
                    match entry {
                        Ok(row) => {
                            // A manual load stays across rescans.
                            path.remember(&mut self.extension_path_history);
                            picker.path = None;
                            picker.error = None;
                            self.select_catalog_row(&mut picker, row);
                        }
                        Err(error) => picker.error = Some(error),
                    }
                }
                _ if is_control_char(key, 'c') => {
                    picker.path = None;
                    picker.error = None;
                }
                _ => match path.edit(key) {
                    Ok(true) => picker.error = None,
                    Ok(false) => {}
                    Err(error) => picker.error = Some(error.into()),
                },
            }
        } else if let Some(form) = &mut picker.form {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) if form.invocation.is_some() => {
                    return UiAction::Continue;
                }
                (KeyCode::Esc, _) => {
                    picker.form = None;
                    picker.error = None;
                }
                _ if is_control_char(key, 'c') && form.invocation.is_some() => {
                    return UiAction::Continue;
                }
                _ if is_control_char(key, 'c') => {
                    picker.form = None;
                    picker.error = None;
                }
                (KeyCode::Up, KeyModifiers::NONE) | (KeyCode::BackTab, _) => {
                    form.active = form.active.checked_sub(1).unwrap_or(form.fields.len() - 1);
                    picker.error = None;
                }
                (KeyCode::Down | KeyCode::Tab, KeyModifiers::NONE) => {
                    form.active = (form.active + 1) % form.fields.len();
                    picker.error = None;
                }
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    let texts = form.texts();
                    let mut read_file = |_, path: &str, limit| read_argument_file(path, limit);
                    match form.manifest.argument_values(&texts, &mut read_file) {
                        Ok(mut values) if form.asked_by.is_some() => {
                            let action = form.asked_by.clone();
                            if let Some(results) = &mut picker.results
                                && let Some((action, value)) = action.zip(values.pop())
                                && let Some(index) = action.asks
                            {
                                let mut all = self.argument_texts(&results.manifest);
                                all.splice(index..=index, texts);
                                self.remember_arguments(&results.manifest.id, all);
                                if let Some(guest) = &mut results.guest {
                                    guest.set_argument(index, value);
                                }
                                let key = ViewKey::Action(action.key);
                                picker.pending = results.event(key).map(Box::new);
                            }
                            picker.form = None;
                            picker.error = None;
                        }
                        Ok(values) => {
                            let manifest = form.manifest.clone();
                            self.remember_arguments(&manifest.id, texts);
                            match self.prepare_integrated_run(
                                &manifest,
                                values,
                                form.invocation.clone().unwrap_or_default(),
                                form.resident.clone(),
                            ) {
                                Ok(run) => {
                                    picker.pending = Some(Box::new(run));
                                    picker.form = None;
                                    picker.error = None;
                                }
                                Err(error) => picker.error = Some(error),
                            }
                        }
                        Err((index, error)) => {
                            form.active = index.min(form.fields.len() - 1);
                            picker.error = Some(error);
                        }
                    }
                }
                (code, modifiers) => match form.text_field_mut().map(|field| field.edit(key)) {
                    Some(Ok(true)) => picker.error = None,
                    Some(Ok(false)) => {}
                    Some(Err(error)) => picker.error = Some(error.into()),
                    None => {
                        if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                            && form.choose(code)
                        {
                            picker.error = None;
                        }
                    }
                },
            }
        } else if let Some(mut run) = picker.question.take() {
            if is_control_char(key, 'c') {
                let early = run.news.report.take();
                self.dialog = Some(Dialog::Extensions(picker));
                self.finish_extension_run(*run, None, early);
                return UiAction::Continue;
            }
            match save::answer(key) {
                Some(true) => {
                    run.decide(Choice::Once);
                    picker.pending = Some(run);
                }
                // The later requests of the run would ask again and again.
                Some(false) => {
                    run.decide(Choice::Run(Decision::Deny));
                    picker.pending = Some(run);
                }
                None => picker.question = Some(run),
            }
        } else if let Some(results) = picker
            .results
            .as_mut()
            .filter(|results| results.effect.is_some())
        {
            match (key.code, key.modifiers, &results.effect) {
                _ if save::answer(key) == Some(true) => {
                    self.dialog = Some(Dialog::Extensions(picker));
                    return UiAction::CarryOutRow;
                }
                (
                    KeyCode::Char('*'),
                    KeyModifiers::NONE | KeyModifiers::SHIFT,
                    Some(RowEffect::OpenLink(url)),
                ) => match copy_text(url, "the link") {
                    Ok(message) => {
                        results.effect = None;
                        picker.error = Some(message);
                    }
                    Err(error) => picker.error = Some(error),
                },
                _ if save::answer(key) == Some(false) => {
                    results.effect = None;
                    picker.error = None;
                }
                _ => {}
            }
        } else if let Some(proposal) = picker
            .results
            .as_mut()
            .and_then(|results| results.proposal.take())
        {
            match save::agrees(key) {
                // A review of cells closes to the pixels view.
                Some(true) if picker.cells => {
                    self.apply_cells(&proposal, "");
                    return UiAction::Continue;
                }
                Some(false) if picker.cells => {
                    self.discard_cells("Changes discarded; the document is unchanged".into());
                    return UiAction::Continue;
                }
                Some(true) => {
                    match self.stage_edit(|editor| editor.apply_extension_edit(&proposal)) {
                        Ok(()) => {
                            self.notice(format!("{}; F9 saves, Ctrl+Z undoes", proposal.staged()));
                            return UiAction::Continue;
                        }
                        Err(error) => picker.error = Some(error),
                    }
                }
                Some(false) => {
                    picker.error = Some("Changes discarded; the document is unchanged".into());
                }
                None => {
                    if let Some(results) = &mut picker.results {
                        results.proposal = Some(proposal);
                    }
                }
            }
        } else if let Some(results) = &mut picker.results {
            let last = results.len().saturating_sub(1);
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) if picker.format || picker.command_origin => {
                    return UiAction::Continue;
                }
                (KeyCode::Esc, _) => {
                    picker.results = None;
                    picker.error = None;
                }
                _ if is_control_char(key, 'c') => return UiAction::Continue,
                (KeyCode::Up, KeyModifiers::NONE) => {
                    *results.selection() = results.selection().saturating_sub(1)
                }
                (KeyCode::Down, KeyModifiers::NONE) => {
                    *results.selection() = (*results.selection() + 1).min(last)
                }
                (KeyCode::PageUp, KeyModifiers::NONE) => {
                    *results.selection() = results.selection().saturating_sub(8)
                }
                (KeyCode::PageDown, KeyModifiers::NONE) => {
                    *results.selection() = (*results.selection() + 8).min(last)
                }
                (KeyCode::Home, KeyModifiers::NONE) => *results.selection() = 0,
                (KeyCode::End, KeyModifiers::NONE) => *results.selection() = last,
                (KeyCode::Left, KeyModifiers::NONE) if results.viewing => {
                    if !results.step_part(false) {
                        results.column = results.column.saturating_sub(VIEW_SCROLL);
                    }
                }
                (KeyCode::Right, KeyModifiers::NONE) if results.viewing => {
                    if !results.step_part(true) {
                        let widest = results.widest_view_row();
                        results.column = (results.column + VIEW_SCROLL)
                            .min(widest.saturating_sub(1) / VIEW_SCROLL * VIEW_SCROLL);
                    }
                }
                (KeyCode::Tab, KeyModifiers::NONE) => {
                    let other_rows = if results.viewing {
                        results.findings.len()
                    } else {
                        results.view.len()
                    };
                    if other_rows > 0 {
                        results.viewing = !results.viewing;
                        picker.pointer = ListPointer::default();
                        picker.error = None;
                    }
                }
                (KeyCode::Enter, KeyModifiers::NONE) if results.viewing => {
                    if let Some(row) = results.view.get(results.view_selected) {
                        let range = match results.selected_part() {
                            Some(part) => Some(results.range(part.link)),
                            None => results.view_range(row),
                        };
                        if row.effect.is_some() {
                            results.effect.clone_from(&row.effect);
                            picker.error = None;
                            self.dialog = Some(Dialog::Extensions(picker));
                            return UiAction::Continue;
                        }
                        match (range, row.command) {
                            (Some(source), Some(RowCommand::Member(view))) => {
                                match self.editor.open_extension_member(
                                    &results.revision,
                                    source,
                                    view,
                                    results.derived.as_deref(),
                                    || false,
                                ) {
                                    Ok(child) => {
                                        picker.error = None;
                                        self.dialog = Some(Dialog::Extensions(picker));
                                        self.enter_member(child);
                                        return UiAction::Continue;
                                    }
                                    Err(error) => picker.error = Some(error.to_string()),
                                }
                            }
                            (_, Some(command)) => {
                                match self.editor.prepare_extension_command(
                                    &results.revision,
                                    range,
                                    command,
                                ) {
                                    Ok(commands) => {
                                        // The commands may open a dialog of
                                        // their own, so close this one first.
                                        drop(picker);
                                        return self.run_deferred_commands(commands);
                                    }
                                    Err(error) => picker.error = Some(error.to_string()),
                                }
                            }
                            (Some(range), None) => {
                                match self.dispatch_checked(Command::GotoFileTarget(range.offset)) {
                                    Ok(_) => {
                                        self.top = self.editor.cursor().get();
                                        self.hex_unaligned = false;
                                        return UiAction::Continue;
                                    }
                                    Err(error) => picker.error = Some(error.to_string()),
                                }
                            }
                            (None, _) if results.guest.is_some() => {
                                picker.pending = results.event(ViewKey::Enter).map(Box::new);
                                picker.error = None;
                            }
                            (None, _) => picker.error = Some("This row has no address".into()),
                        }
                    }
                }
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    if let Some(finding) = results.findings.get(results.selected) {
                        let target = results.target(finding);
                        match self.dispatch_checked(Command::GotoFileTarget(target)) {
                            Ok(_) => {
                                self.top = self.editor.cursor().get();
                                self.hex_unaligned = false;
                                return UiAction::Continue;
                            }
                            Err(error) => picker.error = Some(error.to_string()),
                        }
                    }
                }
                (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT)
                    if results.viewing =>
                {
                    if let Some(key) = ViewKey::from_char(character)
                        && let Some(run) = results.event(key)
                    {
                        picker.pending = Some(Box::new(run));
                        picker.error = None;
                    }
                }
                _ => {}
            }
        } else {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) => return UiAction::Continue,
                _ if is_control_char(key, 'c') => return UiAction::Continue,
                (KeyCode::Up, KeyModifiers::NONE) => {
                    picker.selected = picker.selected.saturating_sub(1);
                    picker.error = None;
                }
                (KeyCode::Down, KeyModifiers::NONE) => {
                    picker.selected = (picker.selected + 1)
                        .min(self.catalog_rows(picker.hidden).len().saturating_sub(1));
                    picker.error = None;
                }
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    let row = self.selected_catalog_row(&picker);
                    let entry = match row {
                        Some(Row::Catalog(index)) => self.extensions.entry(index),
                        _ => None,
                    };
                    match entry {
                        Some(Entry::Analysis(manifest)) if !manifest.arguments.is_empty() => {
                            let texts = self.argument_texts(manifest);
                            picker.form = Some(Box::new(ArgumentForm::new(manifest, &texts)));
                            picker.error = None;
                        }
                        Some(Entry::Analysis(manifest)) => {
                            let manifest = manifest.clone();
                            match self.prepare_analysis_run(&manifest, Vec::new()) {
                                Ok(run) => {
                                    picker.pending = Some(Box::new(run));
                                    picker.error = None;
                                }
                                Err(error) => picker.error = Some(error),
                            }
                        }
                        Some(Entry::Keys { .. }) => {
                            let index = picker.list.catalog.unwrap_or(usize::MAX);
                            if let Some(message) = self.extensions.toggle_keys(index) {
                                self.notice(message);
                            }
                            return UiAction::Continue;
                        }
                        Some(Entry::Operation { operation, .. }) => {
                            let command = Command::RunExtension(operation);
                            let result = match operation {
                                Operation::FirstBlockByte => self
                                    .editor
                                    .dispatch(command)
                                    .map(|_| ())
                                    .map_err(|error| error.to_string()),
                                Operation::InvertBlock => self.apply_structural_edit(command),
                            };
                            match result {
                                Ok(()) => return UiAction::Continue,
                                Err(error) => picker.error = Some(error),
                            }
                        }
                        None => match row {
                            Some(Row::Failure(index)) => {
                                if let Some((file, error)) =
                                    self.extension_discovery.failures.get(index)
                                {
                                    picker.error = Some(format!("{file}: {error}"));
                                }
                            }
                            Some(Row::Unloaded(_)) => {
                                picker.error = Some("Not loaded; F10 loads it".into());
                            }
                            Some(Row::Hem(module))
                                if self.hem.offered(module) && !self.hem.loaded(module) =>
                            {
                                picker.error = Some("Not loaded; F10 loads it".into());
                            }
                            Some(Row::Hem(module)) => match self.select_hem(module) {
                                Ok(dialog) => {
                                    picker.hem = Some(Box::new(dialog));
                                    picker.error = None;
                                }
                                Err(error) => picker.error = Some(error),
                            },
                            Some(Row::Native(index)) => self.ask_native(&mut picker, index),
                            Some(Row::Catalog(_)) | None => {}
                        },
                    }
                }
                // As Enter on the row, with the same questions.
                (KeyCode::Char(letter), KeyModifiers::NONE | KeyModifiers::SHIFT)
                    if self.select_letter(&mut picker, letter) =>
                {
                    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
                    return self.extension_key(picker, enter);
                }
                _ => {}
            }
        }
        self.dialog = Some(Dialog::Extensions(picker));
        UiAction::Continue
    }

    /// Run the commands of an accepted view row, after the dialog has closed.
    /// They move the cursor, so the view starts at it, as after a jump.
    fn run_deferred_commands(&mut self, commands: Vec<Command>) -> UiAction {
        let mut action = UiAction::Continue;
        for command in commands {
            match self.dispatch_checked(command) {
                Ok(next) => action = next,
                Err(error) => {
                    self.notice(error.to_string());
                    break;
                }
            }
            self.top = self.editor.cursor().get();
            self.hex_unaligned = false;
        }
        action
    }

    /// Let the extension in a catalog row follow the cursor, or stop the one
    /// that does. Returns what to say.
    fn toggle_extension_follow(&mut self, index: usize) -> String {
        let Some(Entry::Analysis(manifest)) = self.extensions.entry(index) else {
            return "Only analysis extensions can follow the cursor".into();
        };
        let name = manifest.name.clone();
        if self
            .extension_follower
            .as_ref()
            .is_some_and(|follower| follower.id() == manifest.id)
        {
            self.stop_following();
            return format!("{name} no longer follows the cursor");
        }
        match Follower::new(manifest.clone()) {
            Ok(follower) => {
                self.stop_following();
                self.extension_follower = Some(follower);
                format!("{name} follows the cursor; F3 stops it")
            }
            Err(reason) => reason.into(),
        }
    }

    fn stop_following(&mut self) {
        self.extension_follower = None;
        self.editor.clear_followed_marks();
    }

    /// Whether the extension that follows the cursor has work and nothing
    /// covers the view it marks.
    pub(super) fn follow_pending(&self) -> bool {
        self.dialog.is_none()
            && self.screen_export.is_none()
            && self.macro_replay.is_none()
            && self
                .extension_follower
                .as_ref()
                .is_some_and(|follower| follower.is_pending(&self.editor))
    }

    /// Run one slice of that extension, a few milliseconds. The main loop
    /// calls this between input events. Returns whether to draw again.
    pub(super) fn step_follower(&mut self) -> bool {
        if !self.follow_pending() {
            return false;
        }
        let Some(follower) = &mut self.extension_follower else {
            return false;
        };
        let Some(plugin) = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == follower.id())
            .map(|loaded| Arc::clone(&loaded.plugin))
        else {
            self.stop_following();
            return true;
        };
        let started = Instant::now();
        let loaded = self.extension_plugins.iter().map(|loaded| &*loaded.plugin);
        let step = follower.step(&plugin, loaded, &mut self.editor);
        follower.add_time(started.elapsed());
        match step {
            FollowStep::Idle | FollowStep::Running => false,
            FollowStep::Changed => true,
            FollowStep::Failed(reason) => {
                let message = format!("{} no longer follows the cursor: {reason}", follower.name());
                self.stop_following();
                self.notice(escaped_text(&message));
                true
            }
        }
    }

    /// Load the rest of the extension directory for the first list.
    pub(super) fn discover_extensions_once(&mut self) {
        self.hem.scan(false);
        if !self.extension_discovery.done {
            self.extension_discovery.done = true;
            self.extension_discovery.packages = None;
            self.discover_extensions();
            self.sort_installed_extensions();
            self.restore_edit_decisions();
            self.read_letters();
        }
    }

    /// What is wrong with a `hemkeys.ini`, for the note in the open list.
    pub(super) fn letter_problem(&self) -> Option<String> {
        let (_, mut problems) = self
            .extension_discovery
            .letters
            .assign(&self.extension_entries());
        let more = problems.len().saturating_sub(1);
        let first = problems.drain(..).next()?;
        Some(if more == 0 {
            first
        } else {
            format!("{first}, and {more} more")
        })
    }

    /// Select the entry with this letter, also a hidden one.
    fn select_letter(&self, picker: &mut ExtensionPicker, letter: char) -> bool {
        let (letters, _) = self
            .extension_discovery
            .letters
            .assign(&self.extension_entries());
        let letter = letter.to_ascii_uppercase();
        let Some(&(row, _)) = letters.iter().find(|(_, given)| *given == letter) else {
            return false;
        };
        picker.hidden |= !self.catalog_rows(false).contains(&row);
        self.select_catalog_row(picker, row);
        self.refresh_catalog_state(picker);
        true
    }

    /// Open the extension that names the format of this file, if the editor
    /// finds no header of its own. Returns whether one started.
    pub(super) fn open_format_extension(&mut self) -> bool {
        // The user may name a format view for any file (ADR 0015).
        let named = matches!(self.editor.format_view_choice(), ViewChoice::Selected(_));
        if self.editor.executable().is_some() && !named {
            return false;
        }
        self.discover_extensions_once();
        match self.editor.format_view() {
            Ok(Some(view)) => return self.open_format_view(&view),
            Ok(None) => {}
            Err(error) => {
                self.notice(error);
                return false;
            }
        }
        if self.editor.executable().is_some() {
            return false;
        }
        let Some(index) = self.extensions.format_reader(self.editor.document_mut()) else {
            return false;
        };
        let Some(Entry::Analysis(manifest)) = self.extensions.entry(index) else {
            return false;
        };
        let manifest = manifest.clone();
        let mut picker = ExtensionPicker {
            selected: index,
            ..ExtensionPicker::default()
        };
        match self.prepare_analysis_run(&manifest, Vec::new()) {
            Ok(run) => {
                picker.pending = Some(Box::new(run));
                picker.format = true;
            }
            Err(error) => picker.error = Some(error),
        }
        self.dialog = Some(Dialog::Extensions(picker));
        true
    }

    /// Show the first screen of a plugin's format view.
    fn open_format_view(&mut self, view: &ContributedFormatView) -> bool {
        let Some(index) = (0..self.extensions.len())
            .find(|&index| self.extensions.id(index) == Some(view.plugin.as_str()))
        else {
            return false;
        };
        let Some(Entry::Analysis(manifest)) = self.extensions.entry(index) else {
            return false;
        };
        let manifest = manifest.clone();
        self.open_screen(&manifest);
        true
    }

    /// Reload the directory's extensions. Extensions loaded by path stay.
    fn rescan_extensions(&mut self) {
        // A rescan loads the directory again, including what F9 unloaded.
        self.extension_discovery
            .unloaded
            .retain(|unloaded| !unloaded.discovered);
        for id in std::mem::take(&mut self.extension_discovery.loaded) {
            if let Some(index) = (0..self.extensions.len())
                .find(|index| self.extensions.id(*index) == Some(id.as_str()))
            {
                let _ = self.unload_extension(index);
            }
        }
        self.discover_extensions();
        self.restore_edit_decisions();
        self.hem.scan(true);
        self.read_letters();
    }

    /// Read `hemkeys.ini` beside the HEM modules and beside the plugins.
    fn read_letters(&mut self) {
        self.extension_discovery.letters = letters::Letters::read(
            self.hem.directory.as_deref(),
            self.extension_directory.as_deref(),
        );
    }

    /// Load every `.hxe` file in the extension directory, in byte order of
    /// the file names. A missing directory is not an error.
    fn discover_extensions(&mut self) {
        self.extension_discovery.clear_failures();
        let Some(directory) = self.extension_directory.clone() else {
            return;
        };
        let artifacts = match artifact_paths(&directory) {
            Ok(paths) => paths,
            Err(error) => {
                self.extension_discovery.push_failure(
                    escaped_text(&directory.display().to_string()),
                    error,
                    None,
                );
                return;
            }
        };
        for path in artifacts {
            if self.is_loaded_from(&path) {
                continue;
            }
            if let Err(error) = self.load_from_directory(&path) {
                let file = escaped_text(&path.file_name().unwrap_or_default().to_string_lossy());
                self.extension_discovery
                    .push_failure(file, error, Some(path));
            }
        }
    }

    fn discovery_summary(&self) -> String {
        let loaded = self.extension_discovery.loaded.len();
        match self.extension_discovery.failures.len() {
            0 => format!("Rescanned: {loaded} loaded from the extension directory"),
            failed => format!("Rescanned: {loaded} loaded, {failed} not loaded"),
        }
    }

    /// Decide about what a paused run waits for with a key that also counts for
    /// later runs, and let the run go on.
    fn decide_question(&mut self, picker: &mut ExtensionPicker, action: ExtensionAction) {
        let Some(manifest) = picker.running(&self.extensions).cloned() else {
            return;
        };
        let Some(mut run) = picker.question.take() else {
            return;
        };
        let decision = match action {
            ExtensionAction::Allow | ExtensionAction::Always => Decision::Allow,
            _ => Decision::Deny,
        };
        let permission = match run.question() {
            Some(Question::Request(request)) => Permission::Requests(request.origin()),
            Some(Question::Program {
                command, identity, ..
            }) => Permission::Program(command, identity),
            None => {
                picker.question = Some(run);
                return;
            }
        };
        let recorded = match action {
            ExtensionAction::Always | ExtensionAction::Never => {
                self.save_decision(&manifest, permission, decision)
            }
            _ => self
                .extension_grants
                .set(&manifest, permission, decision)
                .map_err(|error| error.to_string()),
        };
        match recorded {
            Ok(()) => {
                run.decide(Choice::Run(decision));
                picker.error = None;
                picker.pending = Some(run);
            }
            Err(error) => {
                picker.error = Some(error);
                picker.question = Some(run);
            }
        }
    }

    /// Save a decision and store every saved decision. Nothing changes when
    /// storing fails.
    fn save_decision(
        &mut self,
        manifest: &AnalysisManifest,
        permission: Permission<'_>,
        decision: Decision,
    ) -> Result<(), String> {
        let Some(path) = self.extension_grants_path.clone() else {
            return Err("No configuration directory to save the decision in".into());
        };
        let before = self.extension_grants.clone();
        self.extension_grants
            .save(manifest, permission, decision)
            .map_err(|error| error.to_string())?;
        crate::settings::extension_grants::write(&path, self.extension_grants.saved()).inspect_err(
            |_| {
                self.extension_grants = before;
            },
        )
    }

    /// Remove what the editor keeps for the extension in a catalog row: its
    /// private data and the decisions about it.
    fn forget_extension(&mut self, index: usize) -> String {
        let Some(Entry::Analysis(manifest)) = self.extensions.entry(index) else {
            return "Nothing is kept for this command".into();
        };
        let manifest = manifest.clone();
        let mut messages = Vec::new();
        if manifest.storage {
            let removed = match &self.extension_data_directory {
                Some(directory) => extension_data::remove(directory, &manifest.id),
                None => Ok(false),
            };
            messages.push(match removed {
                Ok(true) => format!("Removed the private data of {}", manifest.name),
                Ok(false) => format!("No private data of {}", manifest.name),
                Err(error) => error,
            });
        }
        if manifest.needs_decisions() || !manifest.storage {
            messages.push(self.forget_decisions(&manifest));
        }
        messages.join("; ")
    }

    fn forget_decisions(&mut self, manifest: &AnalysisManifest) -> String {
        let (id, name) = (&manifest.id, &manifest.name);
        if !self.extension_grants.any(manifest) {
            return format!("No decision for {name}");
        }
        let before = self.extension_grants.clone();
        if self.extension_grants.forget(id)
            && let Some(path) = self.extension_grants_path.clone()
            && let Err(error) =
                crate::settings::extension_grants::write(&path, self.extension_grants.saved())
        {
            self.extension_grants = before;
            return error;
        }
        format!("{name} asks again before {}", manifest.protected_effects())
    }

    /// Read the saved decisions again, when the catalog first opens and on
    /// each rescan. They mirror the file, which every change rewrites.
    fn restore_edit_decisions(&mut self) {
        let Some(path) = self.extension_grants_path.clone() else {
            return;
        };
        let restored = crate::settings::extension_grants::read(&path).and_then(|records| {
            self.extension_grants
                .restore(&records)
                .map_err(|error| error.to_string())
        });
        if let Err(error) = restored {
            let file = path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            self.extension_discovery.push_failure(file, error, None);
        }
    }

    /// Remove a local row and its module. Returns the removed name.
    fn unload_extension(&mut self, index: usize) -> Result<String, String> {
        if index >= self.extensions.len() {
            return Err("Fix the extension, then press F4 to rescan".into());
        }
        let descriptor = self
            .extensions
            .unload(index)
            .map_err(|error| error.to_string())?;
        let id = descriptor.id();
        self.extension_plugins.retain(|loaded| loaded.id != id);
        self.extension_screen.take_if(|kept| kept.plugin == id);
        self.install_contributions();
        self.extension_grants.revoke(id);
        self.editor.clear_extension_marks(Some(id));
        if self
            .extension_resident
            .as_ref()
            .is_some_and(|resident| resident.results.manifest.id == id)
        {
            self.extension_resident = None;
        }
        if self
            .extension_follower
            .as_ref()
            .is_some_and(|follower| follower.id() == id)
        {
            self.stop_following();
        }
        self.extension_discovery
            .loaded
            .retain(|loaded| loaded != id);
        Ok(descriptor.name().to_owned())
    }

    /// Register one binary .hxe and note where it came from, so that F6
    /// shows the file and F10 can load it again after F9.
    fn load_extension(&mut self, path: &Path) -> Result<usize, String> {
        let index = self.register_extension(path)?;
        if let Some(id) = self.extensions.id(index) {
            let discovery = &mut self.extension_discovery;
            discovery.unloaded.retain(|unloaded| unloaded.id != id);
            discovery.paths.retain(|(known, _)| known != id);
            discovery.paths.push((id.to_owned(), path.to_path_buf()));
            if !discovery.order.iter().any(|known| known == id) {
                discovery.order.push(id.to_owned());
            }
        }
        Ok(index)
    }

    /// Data extensions need no guest instance; executable extensions
    /// compile the same bytes that supplied metadata.
    fn register_extension(&mut self, path: &Path) -> Result<usize, String> {
        let bytes = read_artifact(path)?;
        let artifact = Artifact::parse(&bytes).map_err(|error| error.to_string())?;
        let manifest = match artifact.descriptor {
            descriptor @ (Descriptor::Operation(_) | Descriptor::Keys(_)) => {
                return self
                    .extensions
                    .register_descriptor(descriptor)
                    .map_err(|error| error.to_string());
            }
            Descriptor::Analysis(manifest) => manifest,
        };
        let plugin = load_module(&bytes, &manifest)?;
        let id = manifest.id.clone();
        let index = self
            .extensions
            .register_analysis(manifest)
            .map_err(|error| error.to_string())?;
        self.extension_plugins.push(LoadedPlugin {
            id,
            plugin: Arc::new(plugin),
            arguments: None,
        });
        self.install_contributions();
        Ok(index)
    }

    /// Give the editor the decoders and address maps of the loaded plugins
    /// (ADR 0015). An architecture or a map disappears with its plugin.
    pub(super) fn install_contributions(&mut self) {
        let plugins = || {
            self.extension_plugins
                .iter()
                .map(|loaded| Arc::clone(&loaded.plugin))
        };
        let decoders = hiewbie_plugin::PluginDecoders::new(plugins(), hiewbie_plugin::monotonic);
        let maps = hiewbie_plugin::PluginAddressMaps::new(plugins(), hiewbie_plugin::monotonic);
        if decoders.is_some() || !self.editor.contributed_architectures().is_empty() {
            self.editor.set_decoders(decoders.map(|decoders| {
                Arc::new(decoders) as Arc<dyn hiewbie_core::instructions::Decoders>
            }));
        }
        if maps.is_some() || !self.editor.address_spaces().is_empty() {
            self.editor.set_address_maps(
                maps.map(|maps| Arc::new(maps) as Arc<dyn hiewbie_core::address_map::AddressMaps>),
            );
        }
        let views = self
            .extension_plugins
            .iter()
            .filter_map(|loaded| loaded.plugin.format_view().cloned())
            .collect();
        self.editor.set_format_views(views);
        let pixels = (0..self.extensions.len())
            .filter_map(|index| match self.extensions.entry(index) {
                Some(Entry::Analysis(manifest)) => Some(manifest.pixel_views()),
                _ => None,
            })
            .flatten()
            .collect();
        self.editor.set_pixel_views(pixels);
    }

    /// Invoke a contributed command through the same analysis runner as F11.
    /// ABI 1 is intentionally limited to one command whose argument list is
    /// the complete legacy list; ABI 2 supports per-command arguments.
    pub(super) fn invoke_extension_command(&mut self, id: &str) -> Result<UiAction, String> {
        let registered = self
            .extensions
            .command(id)
            .ok_or_else(|| "Extension command is no longer registered".to_owned())?;
        let manifest = registered.manifest.clone();
        let command = registered.command.clone();
        if let Some(reason) = self.extension_command_abi_blocker(&manifest, &command) {
            return Err(reason.into());
        }
        let missing = self.extensions.missing_dependency(&manifest);
        let idle = self.editor.can_run_extension() && self.pending_nibble.is_none();
        let context = self
            .editor
            .extension_command_context(&manifest, &command, idle, true);
        if let Some(reason) = command.unavailable_reason(context) {
            return Err(reason.into());
        }
        if let Some(service) = missing {
            return Err(format!("Load an extension that provides {service}"));
        }
        let selected = (0..self.extensions.len())
            .find(|&index| self.extensions.id(index) == Some(manifest.id.as_str()))
            .ok_or_else(|| "Extension command owner is no longer registered".to_owned())?;
        let resident = manifest.integration.as_ref().and_then(|integration| {
            integration
                .views
                .iter()
                .find(|view| integration.commands.get(view.command) == Some(&command))
                .cloned()
        });
        // A pixels view opens by the rules of address maps, or by name.
        if let Some(view) = resident
            .as_ref()
            .filter(|view| view.kind == ResidentViewKind::Pixels)
        {
            let name =
                hiewbie_core::instructions::ContributedName::architecture(&manifest.id, &view.id)
                    .ok_or_else(|| "The pixels view has no valid name".to_owned())?;
            self.editor.pixel_view_applies(name)?;
        }
        let invocation = resident
            .as_ref()
            .map_or_else(|| id.to_owned(), |view| view.full_id(&manifest.id));
        let mut picker = ExtensionPicker {
            selected,
            command_origin: true,
            ..ExtensionPicker::default()
        };
        if let Some(values) = manifest.values_without_form(&command) {
            picker.pending = Some(Box::new(
                self.prepare_integrated_run(&manifest, values, invocation, resident)?,
            ));
        } else {
            let texts = self.argument_texts(&manifest);
            picker.form = Some(Box::new(ArgumentForm::for_command(
                &manifest, &texts, invocation, resident,
            )));
        }
        self.dialog = Some(Dialog::Extensions(picker));
        Ok(UiAction::Continue)
    }

    /// What the user entered last for the module, or what its manifest says.
    fn argument_texts(&self, manifest: &AnalysisManifest) -> Vec<String> {
        self.extension_plugins
            .iter()
            .find(|loaded| loaded.id == manifest.id)
            .and_then(|loaded| loaded.arguments.clone())
            .unwrap_or_else(|| manifest.default_arguments())
    }

    pub(super) fn extension_command_abi_blocker(
        &self,
        manifest: &AnalysisManifest,
        command: &hiewbie_core::extensions::ExtensionCommand,
    ) -> Option<&'static str> {
        let abi = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == manifest.id)
            .and_then(|loaded| loaded.plugin.abi());
        (abi == Some(hiewbie_plugin::ABI))
            .then(|| manifest.legacy_command_blocker(command))
            .flatten()
    }

    fn remember_arguments(&mut self, id: &str, texts: Vec<String>) {
        if let Some(loaded) = self
            .extension_plugins
            .iter_mut()
            .find(|loaded| loaded.id == id)
        {
            loaded.arguments = Some(texts);
        }
    }

    fn prepare_analysis_run(
        &mut self,
        manifest: &AnalysisManifest,
        arguments: Vec<Vec<u8>>,
    ) -> Result<PendingRun, String> {
        self.prepare_analysis_run_with_invocation(manifest, arguments, String::new())
    }

    fn prepare_analysis_run_with_invocation(
        &mut self,
        manifest: &AnalysisManifest,
        arguments: Vec<Vec<u8>>,
        invocation: String,
    ) -> Result<PendingRun, String> {
        self.prepare_integrated_run(manifest, arguments, invocation, None)
    }

    fn prepare_integrated_run(
        &mut self,
        manifest: &AnalysisManifest,
        arguments: Vec<Vec<u8>>,
        invocation: String,
        resident: Option<ResidentView>,
    ) -> Result<PendingRun, String> {
        let given = Given {
            arguments,
            view: self.extension_view,
            invocation,
            ..Given::default()
        };
        self.prepare_run(manifest, given, resident)
    }

    fn prepare_run(
        &mut self,
        manifest: &AnalysisManifest,
        given: Given,
        resident: Option<ResidentView>,
    ) -> Result<PendingRun, String> {
        let plugin = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == manifest.id)
            .map(|loaded| Arc::clone(&loaded.plugin))
            .ok_or_else(|| "Extension module is no longer loaded".to_owned())?;
        let resident = resident.map(|view| {
            let context = plugin_context(
                &self.editor,
                1,
                abi2::FOCUS_RESIDENT_VIEW,
                self.extension_view,
            );
            (view, context)
        });
        PendingRun::prepare(
            &mut self.editor,
            manifest,
            &plugin,
            self.extension_plugins.iter().map(|loaded| &*loaded.plugin),
            given,
            self.extension_data_directory.as_deref(),
            resident,
        )
    }

    pub(super) fn take_extension_run(&mut self) -> Option<PendingRun> {
        let dialog_run = match &mut self.dialog {
            Some(Dialog::Extensions(picker)) => picker.pending.take(),
            Some(Dialog::Screen(panel)) => panel.pending.take(),
            _ => None,
        };
        let mut run = dialog_run.or_else(|| self.extension_resident.as_mut()?.pending.take())?;
        let results = match &self.dialog {
            Some(Dialog::Extensions(picker)) => {
                picker.results.as_ref().map(|results| &results.manifest)
            }
            Some(Dialog::Screen(panel)) if run.resident.is_none() => Some(&panel.manifest),
            _ => self
                .extension_resident
                .as_ref()
                .map(|resident| &resident.results.manifest),
        };
        let source = run.source.as_ref().map(|source| &source.manifest);
        if let Some(manifest) = source.or(results) {
            run.outside.remember(manifest, &self.extension_grants);
        }
        Some(*run)
    }

    /// Show what a run wants to send or start, and wait for a decision.
    pub(super) fn ask_extension_question(&mut self, run: PendingRun) {
        if run.resident.is_some() {
            let id = run
                .source
                .as_ref()
                .map(|source| source.manifest.id.as_str())
                .or_else(|| {
                    self.extension_resident
                        .as_ref()
                        .map(|resident| resident.results.manifest.id.as_str())
                });
            let selected = id
                .and_then(|id| {
                    (0..self.extensions.len()).find(|&index| self.extensions.id(index) == Some(id))
                })
                .unwrap_or(0);
            self.dialog = Some(Dialog::Extensions(ExtensionPicker {
                selected,
                question: Some(Box::new(run)),
                ..ExtensionPicker::default()
            }));
            return;
        }
        if let Some(Dialog::Extensions(picker)) = &mut self.dialog {
            picker.clear_pointer();
            picker.error = None;
            picker.question = Some(Box::new(run));
        }
    }

    /// Keep the private data of a finished run and show the result. `None`
    /// means the user canceled it.
    pub(super) fn finish_extension_run(
        &mut self,
        run: PendingRun,
        result: Option<Result<Report, RunError>>,
        early: Option<Report>,
    ) {
        let kept = self.keep_extension_data(&run, result.as_ref());
        if let Some(id) = self.run_owner(&run) {
            let outcome = match (&result, &early) {
                (Some(Ok(_)), _) => "OK".to_owned(),
                (None | Some(Err(RunError::Plugin(Rejection::Canceled))), Some(_)) => {
                    "Canceled; the partial report was shown".to_owned()
                }
                (None | Some(Err(RunError::Plugin(Rejection::Canceled))), None) => {
                    "Canceled".to_owned()
                }
                (Some(Err(error)), _) => error.to_string(),
            };
            self.extension_discovery.record_result(&id, outcome);
        }
        if run.resident.is_some() {
            self.show_resident_run(run, result, early);
        } else {
            self.show_extension_run(run, result, early);
        }
        if let Err(error) = kept {
            match &mut self.dialog {
                Some(Dialog::Extensions(picker)) => picker.error = Some(error),
                Some(Dialog::Screen(_)) => self.notice(error),
                _ if self.extension_resident.is_some() => {
                    if let Some(resident) = &mut self.extension_resident {
                        resident.stopped = Some(error);
                    }
                }
                _ => self.notice(error),
            }
        }
    }

    fn keep_extension_data(
        &self,
        run: &PendingRun,
        result: Option<&Result<Report, RunError>>,
    ) -> Result<(), String> {
        let Some(Ok(Report {
            stored: Some(data), ..
        })) = result
        else {
            return Ok(());
        };
        let Some(manifest) = self.run_manifest(run) else {
            return Ok(());
        };
        extension_data::write(self.extension_data_directory.as_deref(), manifest, data)
    }

    /// The extension a run belongs to. A view event runs the module of the
    /// open results.
    fn run_manifest<'a>(&'a self, run: &'a PendingRun) -> Option<&'a AnalysisManifest> {
        match (&run.source, &self.dialog) {
            (Some(source), _) => Some(&source.manifest),
            (None, Some(Dialog::Extensions(picker))) => {
                picker.results.as_ref().map(|results| &results.manifest)
            }
            (None, Some(Dialog::Screen(panel))) if run.resident.is_none() => Some(&panel.manifest),
            _ => self
                .extension_resident
                .as_ref()
                .map(|resident| &resident.results.manifest),
        }
    }

    fn run_owner(&self, run: &PendingRun) -> Option<String> {
        self.run_manifest(run).map(|manifest| manifest.id.clone())
    }

    /// The row of the innermost field that has the byte at the cursor.
    fn field_at_cursor(&self, base: FileOffset, rows: &[ViewRow]) -> Option<usize> {
        let at = self.editor.cursor().get().checked_sub(base.get())?;
        field_at(rows, at)
    }

    fn show_resident_run(
        &mut self,
        run: PendingRun,
        result: Option<Result<Report, RunError>>,
        early: Option<Report>,
    ) {
        let PendingRun {
            analysis,
            revision,
            source,
            resident: Some(target),
            ..
        } = run
        else {
            return;
        };
        let result = match (early, result) {
            (Some(report), None | Some(Err(RunError::Plugin(Rejection::Canceled)))) => {
                Some(Ok(report.incomplete()))
            }
            (_, result) => result,
        };
        let pixel_view = (target.view.kind == ResidentViewKind::Pixels)
            .then(|| {
                let plugin = source.as_ref().map_or_else(
                    || {
                        self.extension_resident
                            .as_ref()
                            .map(|resident| resident.results.manifest.id.clone())
                    },
                    |source| Some(source.manifest.id.clone()),
                )?;
                hiewbie_core::instructions::ContributedName::architecture(&plugin, &target.view.id)
            })
            .flatten();
        let mut report = match result {
            Some(Ok(report)) => report,
            failure => {
                let message = match failure {
                    None | Some(Err(RunError::Plugin(Rejection::Canceled))) => {
                        "Resident extension canceled".to_owned()
                    }
                    Some(Err(error)) => {
                        // A pixels view whose plugin failed does not open
                        // again for this document.
                        if let Some(name) = pixel_view {
                            let reason = match &error {
                                RunError::Plugin(rejection) => rejection.to_string(),
                                RunError::Io(_) => error.to_string(),
                            };
                            self.editor.stop_pixel_view(name, reason);
                        }
                        error.to_string()
                    }
                    Some(Ok(_)) => unreachable!(),
                };
                if target.opening {
                    self.dialog = None;
                    self.notice(message);
                } else if let Some(resident) = &mut self.extension_resident {
                    resident.results.guest = None;
                    resident.stopped = Some(message);
                }
                return;
            }
        };
        // Only the reply of a pixels view to a key proposes bytes.
        let edited = report.edited.take();
        if (edited.is_some() && pixel_view.is_none()) || report.derived.is_some() {
            let message = "A resident view cannot propose an edit or derived file".to_owned();
            if target.opening {
                self.dialog = None;
                self.notice(message);
            } else if let Some(resident) = &mut self.extension_resident {
                resident.results.guest = None;
                resident.stopped = Some(message);
            }
            return;
        }
        if target.opening {
            let Some(source) = source else {
                self.dialog = None;
                self.notice("Resident view opening lost its document source");
                return;
            };
            let finding_actions = self
                .editor
                .extension_finding_actions(&source.manifest.id, !report.findings.is_empty());
            let at_cursor = self.field_at_cursor(source.base, &report.view);
            self.extension_resident = Some(Box::new(ResidentExtension {
                view: target.view,
                results: Results {
                    guest: Some(analysis),
                    manifest: source.manifest,
                    message: report.message,
                    derived: None,
                    base: source.base,
                    revision,
                    findings: report.findings,
                    selected: 0,
                    viewing: true,
                    view_selected: at_cursor.unwrap_or(0),
                    view: report.view,
                    image_index: false,
                    column: 0,
                    view_column: 0,
                    view_columns: 0,
                    size: source.view,
                    proposal: None,
                    effect: None,
                    unavailable: report.unavailable,
                    finding_actions,
                },
                context: target.context,
                focused: true,
                pending: None,
                stopped: report.problem.map(|problem| escaped_text(&problem)),
                pointer: ListPointer::default(),
                pixels: pixel_view
                    .map(|_| Box::new(PixelView::new(report.pixels.unwrap_or_default()))),
                help: None,
                window: false,
            }));
            self.dialog = None;
        } else if let Some(resident) = &mut self.extension_resident
            && resident.view.id == target.view.id
        {
            let cursor = target.context.document.cursor;
            let moved = resident.context.document.cursor != cursor;
            resident.context = target.context;
            if let Some(pixels) = &mut resident.pixels {
                let grid = report.pixels.take().unwrap_or_default();
                if edited.is_some() {
                    pixels.preview(grid, resident.results.message.clone());
                } else {
                    pixels.replace(grid);
                }
            }
            let proposed = edited.map(|edited| (edited, revision.clone()));
            resident.results.revision = revision;
            resident.results.finding_actions = resident
                .results
                .finding_actions
                .with_findings(!report.findings.is_empty());
            resident.results.guest = Some(analysis);
            resident.results.unavailable = report.unavailable;
            resident.results.message = report.message;
            resident.results.findings = report.findings;
            resident.results.view_selected = field_row(
                &resident.results.view,
                resident.results.view_selected,
                &report.view,
                moved
                    .then(|| cursor.checked_sub(resident.results.base.get()))
                    .flatten(),
            );
            resident.results.view = report.view;
            resident.results.viewing = true;
            resident.stopped = report.problem.map(|problem| escaped_text(&problem));
            resident.pending = None;
            if matches!(&self.dialog, Some(Dialog::Extensions(picker)) if !picker.cells) {
                self.dialog = None;
            }
            if let Some((edited, revision)) = proposed {
                self.review_cells(edited, revision);
            }
        }
    }

    /// Show a finished analysis. A session decision for the module applies or
    /// discards a proposal without asking. `early` is what the analysis
    /// showed last before it was done.
    fn show_extension_run(
        &mut self,
        run: PendingRun,
        result: Option<Result<Report, RunError>>,
        early: Option<Report>,
    ) {
        if matches!(self.dialog, Some(Dialog::Screen(_))) {
            self.finish_screen_run(run, result);
            return;
        }
        let Some(Dialog::Extensions(picker)) = &mut self.dialog else {
            return;
        };
        let PendingRun {
            analysis,
            revision,
            source,
            ..
        } = run;
        let Some(run) = source else {
            picker.clear_pointer();
            picker.error = match result {
                Some(Ok(mut report)) => {
                    let problem = report.problem.take();
                    if let Some(results) = &mut picker.results {
                        results.redraw(report, analysis);
                    }
                    problem.map(|problem| escaped_text(&problem))
                }
                None | Some(Err(RunError::Plugin(Rejection::Canceled))) => {
                    Some(format!("Canceled; {VIEW_STOPPED}"))
                }
                Some(Err(failure)) => Some(format!("{failure}; {VIEW_STOPPED}")),
            };
            return;
        };
        let mut error = None;
        // What the analysis showed before the host ended it is still right.
        // It cannot propose an edit, so it just opens.
        let result = match (early, result) {
            (Some(early), None | Some(Err(RunError::Plugin(Rejection::Canceled)))) => {
                Some(Ok(early.incomplete()))
            }
            (Some(early), Some(Err(RunError::Plugin(limit)))) if limit.is_stop() => {
                error = Some(RunError::Plugin(limit).to_string());
                Some(Ok(early.incomplete()))
            }
            (_, result) => result,
        };
        let results = match result {
            Some(Ok(report)) => {
                if let Some(problem) = &report.problem {
                    error = Some(escaped_text(problem));
                }
                // Only plain, read-only address lists qualify. Rich views retain
                // their own styles, prompts, actions, and viewport dimensions.
                let first_link = first_index_link(&run.manifest, &report);
                let mut proposal = match report.edited {
                    Some(_)
                        if let Some(reason) = self.editor.extension_edit_blocker(&run.manifest) =>
                    {
                        error = Some(format!("Proposed changes discarded: {reason}"));
                        None
                    }
                    Some(edited) => {
                        match ProposedEdit::new(
                            self.editor.document_mut(),
                            run.base,
                            revision.clone(),
                            run.input,
                            edited,
                        ) {
                            Ok(proposal) => proposal,
                            Err(rejection) => {
                                error = Some(rejection.to_string());
                                None
                            }
                        }
                    }
                    None => None,
                };
                let name = &run.manifest.name;
                match (
                    &proposal,
                    self.extension_grants
                        .decision(&run.manifest, Permission::Edits),
                ) {
                    (Some(edit), Some(Decision::Allow)) => {
                        match self.stage_edit(|editor| editor.apply_extension_edit(edit)) {
                            Ok(()) => {
                                self.dialog = None;
                                self.notice(format!(
                                    "{}; {name} edits allowed until unload",
                                    edit.staged()
                                ));
                                return;
                            }
                            Err(rejection) => error = Some(rejection),
                        }
                        proposal = None;
                    }
                    (Some(_), Some(Decision::Deny)) => {
                        error =
                            Some("Proposed changes discarded: edits denied until unload".into());
                        proposal = None;
                    }
                    _ => {}
                }
                let finding_actions = self
                    .editor
                    .extension_finding_actions(&run.manifest.id, !report.findings.is_empty());
                Some(Box::new(Results {
                    guest: report.interactive.then_some(analysis),
                    manifest: run.manifest,
                    message: report.message,
                    derived: report.derived,
                    base: run.base,
                    revision,
                    findings: report.findings,
                    selected: 0,
                    viewing: !report.view.is_empty(),
                    view_selected: first_link
                        .or_else(|| self.field_at_cursor(run.base, &report.view))
                        .unwrap_or(0),
                    view: report.view,
                    image_index: first_link.is_some(),
                    column: 0,
                    view_column: 0,
                    view_columns: 0,
                    size: run.view,
                    proposal,
                    effect: None,
                    unavailable: report.unavailable,
                    finding_actions,
                }))
            }
            None | Some(Err(RunError::Plugin(Rejection::Canceled))) => {
                error = Some("Extension canceled; the document is unchanged".into());
                None
            }
            Some(Err(failure)) => {
                error = Some(failure.to_string());
                None
            }
        };
        if let Some(Dialog::Extensions(picker)) = &mut self.dialog {
            picker.clear_pointer();
            picker.error = error;
            // Without results the catalog shows the reason, as after F11.
            picker.format &= results.is_some();
            if results.is_some() {
                picker.results = results;
            }
        }
    }

    /// Run a pending analysis on this thread, for tests without a terminal.
    #[cfg(test)]
    pub(super) fn run_pending_extension(&mut self) -> bool {
        let Some(mut run) = self.take_extension_run() else {
            return false;
        };
        match run.analyze_here(&mut self.editor).transpose() {
            Some(result) => self.finish_extension_run(run, Some(result), None),
            None => self.ask_extension_question(run),
        }
        true
    }

    /// Save the output to the path that the user entered, which the prompt keeps
    /// until the file is written.
    fn output_path(&mut self, mut picker: ExtensionPicker, path: String, append: bool) -> UiAction {
        let action = if path.is_empty() {
            picker.error = Some("Enter an output path".into());
            UiAction::Continue
        } else {
            let path = path.into();
            UiAction::SaveExtensionOutput { path, append }
        };
        self.dialog = Some(Dialog::Extensions(picker));
        action
    }

    pub(super) fn extension_mouse(&mut self, event: MouseEvent, now: Instant) -> Option<UiAction> {
        let Some(Dialog::Extensions(picker)) = &mut self.dialog else {
            return None;
        };
        if picker.hem.is_some() {
            return Some(UiAction::Continue);
        }
        let gesture = picker.pointer.gesture(event, now)?;
        if picker.info.is_some() || picker.native.is_some() {
            // The Info box covers the list: a click outside closes it.
            return Some(match gesture {
                ListGesture::Close => self.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
                _ => UiAction::Continue,
            });
        }
        let column = picker.pointer.column(event);
        let code = match gesture {
            ListGesture::Close => KeyCode::Esc,
            ListGesture::Scroll(true) => KeyCode::Down,
            ListGesture::Scroll(false) => KeyCode::Up,
            ListGesture::Select(index) => {
                picker.select(index);
                picker.select_column(column);
                picker.error = None;
                return Some(UiAction::Continue);
            }
            ListGesture::Activate(index) => {
                picker.select(index);
                picker.select_column(column);
                KeyCode::Enter
            }
        };
        Some(self.key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    /// Note how much of a view fits into the terminal. A module that asked for
    /// the size draws its open view again.
    pub(super) fn fit_extension_view(&mut self, area: Rect) {
        self.fit_screen(area);
        self.extension_view = self.extension_resident.as_ref().map_or_else(
            || view_size(area),
            |resident| resident_view_size(area, resident.focused),
        );
        if let Some(Dialog::Extensions(picker)) = &mut self.dialog
            && picker.pending.is_none()
            && picker.question.is_none()
            && let Some(results) = &mut picker.results
            && results.viewing
            && results.manifest.view
            && results.proposal.is_none()
            && results.size != self.extension_view
        {
            results.size = self.extension_view;
            picker.pending = results.event(ViewKey::Resized).map(Box::new);
        }
    }

    /// Coalesce subscribed editor changes into one ABI 2 update. The previous
    /// rows stay visible while the worker runs.
    pub(super) fn schedule_resident_extension(&mut self) {
        let Some((old, subscriptions, focused, has_pending)) =
            self.extension_resident.as_ref().map(|resident| {
                (
                    resident.context,
                    resident.view.subscriptions.clone(),
                    resident.focused,
                    resident.pending.is_some(),
                )
            })
        else {
            return;
        };
        if has_pending {
            return;
        }
        let context = plugin_context(
            &self.editor,
            old.sequence.saturating_add(1),
            if focused {
                abi2::FOCUS_RESIDENT_VIEW
            } else {
                abi2::FOCUS_EDITOR
            },
            self.extension_view,
        );
        let events = context_events(old, context, &subscriptions);
        if events == 0 {
            return;
        }
        let revision = match self.editor.document().revision() {
            Ok(revision) => revision,
            Err(error) => {
                if let Some(resident) = &mut self.extension_resident {
                    resident.stopped = Some(error.to_string());
                }
                return;
            }
        };
        let Some(resident) = &mut self.extension_resident else {
            return;
        };
        let Some(mut analysis) = resident.results.guest.take() else {
            return;
        };
        analysis.set_context(context);
        if !analysis.update(events) {
            resident.results.guest = Some(analysis);
            resident.stopped = Some("The resident view refused its context update".into());
            return;
        }
        resident.pending = Some(Box::new(PendingRun {
            analysis,
            revision,
            source: None,
            resident: Some(ResidentRunTarget {
                view: resident.view.clone(),
                context,
                opening: false,
            }),
            outside: Outside::default(),
            spent: Duration::ZERO,
            news: News::default(),
        }));
    }

    fn start_resident_action(&mut self, character: char) {
        if !character.is_ascii_graphic() {
            return;
        }
        let revision = match self.editor.document().revision() {
            Ok(revision) => revision,
            Err(error) => {
                self.notice(error.to_string());
                return;
            }
        };
        let Some(resident) = &mut self.extension_resident else {
            return;
        };
        if resident.pending.is_some() {
            return;
        }
        let Some(mut analysis) = resident.results.guest.take() else {
            resident.stopped = Some("The resident view no longer takes actions".into());
            return;
        };
        let mut context = plugin_context(
            &self.editor,
            resident.context.sequence.saturating_add(1),
            abi2::FOCUS_RESIDENT_VIEW,
            self.extension_view,
        );
        match &resident.pixels {
            // A grid has at most 256 by 256 cells.
            Some(pixels) => {
                context.view_row = u32::from(pixels.cursor.y);
                context.view_column = u32::from(pixels.cursor.x);
            }
            None => {
                context.view_row = resident.results.view_selected as u32;
                context.view_column = resident.results.selected_column() as u32;
            }
        }
        context.action = i64::from(u32::from(character));
        analysis.set_context(context);
        if !analysis.update(abi2::EVENT_ACTION) {
            resident.results.guest = Some(analysis);
            resident.stopped = Some("The resident view refused its action".into());
            return;
        }
        resident.pending = Some(Box::new(PendingRun {
            analysis,
            revision,
            source: None,
            resident: Some(ResidentRunTarget {
                view: resident.view.clone(),
                context,
                opening: false,
            }),
            outside: Outside::default(),
            spent: Duration::ZERO,
            news: News::default(),
        }));
    }

    /// Escape closes a hidden resident view even when it first has to cancel
    /// that view's subscribed redraw.
    pub(super) fn close_unfocused_resident_after_cancel(
        &mut self,
        eligible: bool,
        canceled_by: Option<KeyEvent>,
    ) {
        let escape = canceled_by
            .is_some_and(|key| key.code == KeyCode::Esc && key.modifiers == KeyModifiers::NONE);
        if eligible && escape {
            self.extension_resident = None;
        }
    }

    /// Keys of a resident view, or Tab from the editor to focus it.
    pub(super) fn resident_key(&mut self, key: KeyEvent) -> Option<UiAction> {
        let focused = self.extension_resident.as_ref()?.focused;
        if !focused {
            if key.code == KeyCode::Tab && key.modifiers == KeyModifiers::NONE {
                if let Some(resident) = &mut self.extension_resident {
                    resident.focused = true;
                }
                self.schedule_resident_extension();
                return Some(UiAction::Continue);
            }
            if key.code == KeyCode::Esc && key.modifiers == KeyModifiers::NONE {
                self.extension_resident = None;
                return Some(UiAction::Continue);
            }
            return None;
        }
        let mut resident = self.extension_resident.take()?;
        let Some(key) = Help::route_key(&mut resident.help, key) else {
            self.extension_resident = Some(resident);
            return Some(UiAction::Continue);
        };
        if (key.code, key.modifiers) == (KeyCode::F(1), KeyModifiers::NONE) {
            resident.help = Some(Self::resident_help(&resident));
            self.extension_resident = Some(resident);
            return Some(UiAction::Continue);
        }
        if resident.pixels.is_some() {
            return Some(self.pixel_key(resident, key));
        }
        let last = resident.results.view.len().saturating_sub(1);
        match (key.code, key.modifiers) {
            (KeyCode::Esc | KeyCode::Tab, KeyModifiers::NONE) => {
                resident.focused = false;
                self.extension_resident = Some(resident);
                self.schedule_resident_extension();
                return Some(UiAction::Continue);
            }
            (KeyCode::Up, KeyModifiers::NONE) => {
                resident.results.view_selected = resident.results.view_selected.saturating_sub(1)
            }
            (KeyCode::Down, KeyModifiers::NONE) => {
                resident.results.view_selected = (resident.results.view_selected + 1).min(last)
            }
            (KeyCode::PageUp, KeyModifiers::NONE) => {
                resident.results.view_selected = resident.results.view_selected.saturating_sub(8)
            }
            (KeyCode::PageDown, KeyModifiers::NONE) => {
                resident.results.view_selected = (resident.results.view_selected + 8).min(last)
            }
            (KeyCode::Home, KeyModifiers::NONE) => resident.results.view_selected = 0,
            (KeyCode::End, KeyModifiers::NONE) => resident.results.view_selected = last,
            (KeyCode::Left, KeyModifiers::NONE) => {
                if !resident.results.step_part(false) {
                    resident.results.column = resident.results.column.saturating_sub(VIEW_SCROLL);
                }
            }
            (KeyCode::Right, KeyModifiers::NONE) => {
                if !resident.results.step_part(true) {
                    let widest = resident.results.widest_view_row();
                    resident.results.column = (resident.results.column + VIEW_SCROLL)
                        .min(widest.saturating_sub(1) / VIEW_SCROLL * VIEW_SCROLL);
                }
            }
            (KeyCode::Enter, KeyModifiers::NONE) => {
                let selected = resident.results.view_selected;
                let Some(row) = resident.results.view.get(selected) else {
                    self.extension_resident = Some(resident);
                    return Some(UiAction::Continue);
                };
                let range = match resident.results.selected_part() {
                    Some(part) => Some(resident.results.range(part.link)),
                    None => resident.results.view_range(row),
                };
                let command = row.command;
                let revision = resident.results.revision.clone();
                resident.focused = false;
                self.extension_resident = Some(resident);
                return Some(match (range, command) {
                    (_, Some(command)) => match self
                        .editor
                        .prepare_extension_command(&revision, range, command)
                    {
                        Ok(commands) => self.run_deferred_commands(commands),
                        Err(error) => {
                            self.notice(error.to_string());
                            UiAction::Continue
                        }
                    },
                    (Some(range), None) => {
                        match self.dispatch_checked(Command::GotoFileTarget(range.offset)) {
                            Ok(action) => {
                                self.top = self.editor.cursor().get();
                                self.hex_unaligned = false;
                                action
                            }
                            Err(error) => {
                                self.notice(error.to_string());
                                UiAction::Continue
                            }
                        }
                    }
                    (None, None) => {
                        self.notice("This resident row has no address");
                        UiAction::Continue
                    }
                });
            }
            (KeyCode::Char(character), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                self.extension_resident = Some(resident);
                self.start_resident_action(character);
                return Some(UiAction::Continue);
            }
            _ => {}
        }
        self.extension_resident = Some(resident);
        Some(UiAction::Continue)
    }

    pub(super) fn clear_resident_pointer(&mut self) {
        if let Some(resident) = &mut self.extension_resident {
            resident.pointer = ListPointer::default();
        }
    }

    pub(super) fn resident_mouse(&mut self, event: MouseEvent, now: Instant) -> Option<UiAction> {
        const ESCAPE: KeyEvent = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        let bar = self.viewport_area.bottom().saturating_sub(1);
        let (gesture, column, inside) = {
            let resident = self.extension_resident.as_mut()?;
            if let Some(help) = &mut resident.help {
                return match help.mouse(event, now) {
                    Some(true) => self.resident_key(ESCAPE),
                    _ => Some(UiAction::Continue),
                };
            }
            // Under a window the document takes no clicks, as under a dialog.
            let inside = resident.pointer.contains(event)
                || (resident.window && resident.focused && event.row < bar);
            let column = resident.pointer.column(event);
            (resident.pointer.gesture(event, now), column, inside)
        };
        if self
            .extension_resident
            .as_ref()
            .is_some_and(|resident| resident.pixels.is_some())
        {
            return match gesture {
                Some(gesture) => self.pixel_gesture(gesture, column),
                None => inside.then_some(UiAction::Continue),
            };
        }
        let select = |resident: &mut ResidentExtension, index| {
            resident.focused = true;
            resident.results.view_selected = index;
            resident.results.view_column =
                resident.results.column + usize::from(column.saturating_sub(ADDRESS_COLUMNS));
        };
        match gesture {
            Some(ListGesture::Select(index)) => {
                let resident = self.extension_resident.as_mut()?;
                select(resident, index);
                Some(UiAction::Continue)
            }
            Some(ListGesture::Activate(index)) => {
                select(self.extension_resident.as_mut()?, index);
                self.resident_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            }
            Some(ListGesture::Scroll(forward)) => {
                self.extension_resident.as_mut()?.focused = true;
                self.resident_key(KeyEvent::new(
                    if forward { KeyCode::Down } else { KeyCode::Up },
                    KeyModifiers::NONE,
                ))
            }
            Some(ListGesture::Close) => self.resident_key(ESCAPE),
            None if inside => Some(UiAction::Continue),
            None => None,
        }
    }
}

impl Ui<FileSource> {
    /// Save the open results' output to a new file, to the end of any file, or,
    /// for text, to the clipboard with `*`.
    pub(super) fn save_extension_output(&mut self, path: &Path, append: bool) {
        if let Some(output) = self.screen_output() {
            // A new file only: the prompt names no file to replace.
            let saved = file::write_new_file(self.editor.document().source(), path, output)
                .map_err(|error| error.to_string());
            self.finish_screen_output(saved);
            return;
        }
        let Some(Dialog::Extensions(picker)) = &mut self.dialog else {
            return;
        };
        let Some(results) = &picker.results else {
            return;
        };
        let Some((derived, kind)) = results.derived.as_deref().zip(results.manifest.output) else {
            return;
        };
        let saved = if path == Path::new("*") {
            copy_output(derived, kind)
        } else {
            let source = self.editor.document().source();
            let (write, done): (fn(&_, &_, &_) -> _, _) = if append {
                (file::append_to_file, "Appended")
            } else {
                (file::write_new_file, "Saved")
            };
            write(source, path, derived)
                .map(|()| {
                    format!(
                        "{done} {} bytes to {}",
                        derived.len(),
                        escaped_text(&path.to_string_lossy())
                    )
                })
                .map_err(|error| error.to_string())
        };
        match saved {
            Ok(message) => {
                if let Some(path) = picker.path.take() {
                    path.remember(&mut self.extension_output_history);
                }
                picker.error = Some(message);
            }
            Err(error) => picker.error = Some(error),
        }
    }
}

impl Ui<FileSource> {
    /// Do what the accepted row asks for, after the user confirmed it.
    pub(super) fn carry_out_row(&mut self) {
        let Some(Dialog::Extensions(picker)) = &self.dialog else {
            return;
        };
        let Some(effect) = picker.effect().cloned() else {
            return;
        };
        let done = match &effect {
            RowEffect::OpenLink(url) => {
                crate::web_link::open(url).map(|()| "The browser has the link".into())
            }
            RowEffect::SetModified(seconds) => self.set_file_time(*seconds),
        };
        let Some(Dialog::Extensions(picker)) = &mut self.dialog else {
            return;
        };
        picker.error = Some(match done {
            Ok(message) => {
                if let Some(results) = &mut picker.results {
                    results.effect = None;
                }
                message
            }
            Err(error) => error,
        });
    }

    fn set_file_time(&mut self, seconds: u64) -> Result<String, String> {
        if self.editor.is_read_only() {
            return Err("The file is open for reading only".into());
        }
        if self.editor.document().is_dirty() {
            return Err("Save or discard the changes of the file first".into());
        }
        let source = self.editor.document().source();
        let before = source
            .display_metadata()
            .and_then(|(file, _)| file.modified());
        let (refreshed, recorded) = source
            .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .map_err(|error| error.to_string())?;
        self.editor.refresh_source(refreshed);
        let before = before.map_or_else(|_| "unknown".into(), utc_time);
        Ok(format!("The time was {before}, now {}", utc_time(recorded)))
    }
}

/// What the user has to know before the editor does what a row asks for.
fn effect_lines(effect: &RowEffect) -> Vec<String> {
    match effect {
        // Only printable ASCII, so a character is one column.
        RowEffect::OpenLink(url) => {
            let mut lines = long_lines(url);
            lines.push("Your web browser sends it to that server".into());
            lines.push("It can contain parts of the open file".into());
            lines
        }
        RowEffect::SetModified(seconds) => vec![
            format!(
                "  {} UTC",
                utc_time(UNIX_EPOCH + Duration::from_secs(*seconds))
            ),
            "This is the new modification time; the bytes stay as they are".into(),
            "The editor cannot undo it".into(),
        ],
    }
}

fn copy_output(derived: &[u8], kind: OutputKind) -> Result<String, String> {
    let text = match kind {
        OutputKind::Text => std::str::from_utf8(derived).map_err(|error| error.to_string())?,
        OutputKind::Bytes => return Err("Only text output can go to the clipboard".into()),
    };
    copy_text(text, &format!("{} bytes of text", text.len()))
}

/// Copy a text, and say where it went.
fn copy_text(text: &str, what: &str) -> Result<String, String> {
    clipboard::write(text)
        .map(|copied| match copied {
            Copied::Clipboard => format!("Copied {what}"),
            Copied::Terminal => format!("Sent {what} to the terminal's clipboard"),
        })
        .map_err(|error| error.to_string())
}

impl From<io::Error> for RunError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Run a pending guest call on a worker thread. Esc and Ctrl+C cancel it
/// between instruction-budget slices.
pub(super) fn run(
    ui: &mut Ui<FileSource>,
    terminal: &mut Terminal<EditorBackend<impl Write>>,
    guard: &mut TerminalGuard,
    mut run: PendingRun,
    deferred_input: &mut save::DeferredInputs,
) -> io::Result<()> {
    let started = Instant::now();
    let close_unfocused_resident = run.resident.as_ref().is_some_and(|target| {
        !target.opening
            && ui
                .extension_resident
                .as_ref()
                .is_some_and(|resident| !resident.focused)
    });
    // An analysis shows the progress panel at once, a view event only when
    // the guest takes a moment.
    let shown = Cell::new(false);
    let stopping = Cell::new(false);
    let base = run
        .source
        .as_ref()
        .map_or(FileOffset::new(0), |source| source.base);
    let latest = Mutex::new(std::mem::take(&mut run.news));
    let new_rows = AtomicBool::new(false);
    let terminal = RefCell::new(terminal);
    let guard = RefCell::new(guard);
    let show = |canceled| {
        if !shown.replace(true) {
            guard.borrow_mut().set_input_caret(None)?;
        }
        stopping.set(canceled);
        let latest = latest.lock().unwrap_or_else(PoisonError::into_inner);
        terminal
            .borrow_mut()
            .draw(|frame| render_run(frame, base, &latest, canceled))?;
        io::Result::Ok(())
    };
    if run.source.is_some() {
        show(false)?;
    }
    let resumed = Cell::new(false);
    // Keys typed ahead on the screens of a format view reach them in order.
    // Escape stops a call only when the user can see that it runs.
    let screens = run.analysis.draws_screens();
    let completion = || {
        if screens || !shown.get() {
            save::Completion::Drain
        } else {
            save::Completion::AwaitCancel
        }
    };
    let (result, canceled_by) = save::prepare_cancellable_when(
        completion,
        |canceled| {
            run.run(&mut ui.editor, canceled, &mut |news| {
                let mut latest = latest.lock().unwrap_or_else(PoisonError::into_inner);
                latest.progress = news.progress.or(latest.progress.take());
                latest.report = news.report.or(latest.report.take());
                new_rows.store(true, Ordering::Release);
            })
        },
        |timeout| {
            let due = !shown.get() && started.elapsed() >= EVENT_PROGRESS_DELAY;
            let news = shown.get() && !stopping.get() && new_rows.swap(false, Ordering::Acquire);
            if due || news {
                show(false)?;
            }
            guard.borrow_mut().poll_worker_input(timeout, &resumed)
        },
        |key| save::cancels_worker(key) && (!screens || shown.get() || key.code != KeyCode::Esc),
        |canceled| {
            redraw_after_worker_resume(&mut terminal.borrow_mut(), &resumed)?;
            show(canceled)
        },
        deferred_input,
    )?;
    redraw_after_worker_resume(&mut terminal.borrow_mut(), &resumed)?;
    let latest = latest.into_inner().unwrap_or_else(PoisonError::into_inner);
    match result.map(Result::transpose) {
        Some(None) => {
            run.news = latest;
            ui.ask_extension_question(run);
        }
        Some(result) => ui.finish_extension_run(run, result, latest.report),
        None => ui.finish_extension_run(run, None, latest.report),
    }
    ui.close_unfocused_resident_after_cancel(close_unfocused_resident, canceled_by);
    Ok(())
}

/// Rows of a dialog for an address, a command or a path. The rest of a longer
/// one is not shown.
const LONG_ROWS: usize = 4;
/// What a row of the question has room for after two spaces, in a terminal of
/// 80 columns.
const LONG_COLUMNS: usize = 66;

fn long_lines(text: &str) -> Vec<String> {
    let text: Vec<char> = text.chars().collect();
    // The question centers each row. A full width keeps the rest of a long text
    // below its start.
    let width = if text.len() > LONG_COLUMNS {
        LONG_COLUMNS
    } else {
        0
    };
    let rows = text.chunks(LONG_COLUMNS).take(LONG_ROWS);
    let mut lines: Vec<String> = rows
        .map(|row| format!("  {:width$}", row.iter().collect::<String>()))
        .collect();
    let hidden = text.len().saturating_sub(LONG_ROWS * LONG_COLUMNS);
    if hidden > 0 {
        lines.push(format!("  and {hidden} more characters"));
    }
    lines
}

const fn wish(question: Question<'_>) -> &'static str {
    match question {
        Question::Request(_) => "wants to send a request",
        Question::Program { .. } => "wants to run a program",
    }
}

/// What the user has to know for the decision about a request or a program.
fn question_lines(question: Question<'_>) -> Vec<String> {
    match question {
        Question::Request(request) => {
            let mut lines = request_lines(request);
            lines.push("It can contain parts of the open file".into());
            lines.push("Allow and Deny count for this server until unload".into());
            lines
        }
        Question::Program {
            command,
            input,
            path,
            ..
        } => {
            let mut lines = long_lines(command);
            lines.push(format!("{} is", program_name(command)));
            lines.extend(long_lines(&escaped_text(&path.display().to_string())));
            if command.contains(DOCUMENT_WORD) {
                lines.push(format!(
                    "{DOCUMENT_WORD} is a copy of the file with its changes"
                ));
            }
            if input > 0 {
                lines.push(format!("It gets {input} bytes of input from the extension"));
            }
            lines.push("It has all your rights, and the editor does not limit it".into());
            lines.push("Allow and Deny count for this command until unload".into());
            lines
        }
    }
}

/// What a request sends, for the question about it. A request has only
/// printable ASCII, so a character is one column.
fn request_lines(request: &Request) -> Vec<String> {
    let mut lines = vec![format!("{} to", request.method.name())];
    lines.extend(long_lines(&request.url));
    let names: Vec<&str> = request
        .headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    let mut sent = Vec::new();
    if !names.is_empty() {
        sent.push(format!("headers {}", names.join(", ")));
    }
    if !request.body.is_empty() {
        sent.push(format!("{} bytes of data", request.body.len()));
    }
    if !sent.is_empty() {
        lines.push(format!("with {}", sent.join(" and ")));
    }
    lines
}

/// A view row after its address, without the first `hidden` characters. The
/// selected row keeps its own colors, which are readable for every role, and
/// shows the linked part at the `selected` column with its address.
fn view_line(
    base: FileOffset,
    row: &ViewRow,
    mut hidden: usize,
    selected: Option<usize>,
) -> Line<'static> {
    let part = selected
        .and_then(|column| row.part_at(column))
        .map(|part| &row.parts[part]);
    let link = part.map(|part| part.link).or(row.link);
    let mut line = Line::raw(link.map_or_else(
        || " ".repeat(ADDRESS_COLUMNS.into()),
        |(offset, _)| format!("{:08X} ", base.get() + offset),
    ));
    let mut add = |text: &str, style| {
        let shown: String = text.chars().skip(hidden).collect();
        hidden = hidden.saturating_sub(text.chars().count());
        line.push_span(Span::styled(escaped_text(&shown), style));
    };
    match part {
        Some(part) => {
            let text: Vec<char> = row.text.chars().collect();
            let (before, rest) = text.split_at(part.start);
            let (linked, after) = rest.split_at(part.len);
            for (text, style) in [
                (before, Style::new()),
                (linked, PART),
                (after, Style::new()),
            ] {
                add(&text.iter().collect::<String>(), style);
            }
        }
        None => {
            for (text, role) in row.segments() {
                let role = role.filter(|_| selected.is_none());
                add(text, role.map_or_else(Style::new, role_style));
            }
        }
    }
    line
}

/// The offset has the color that the bytes get with F3, except in the selected
/// row.
fn finding_line(base: FileOffset, finding: &Finding, colored: bool) -> Line<'static> {
    let color = finding.color.filter(|_| colored);
    let style = color.map_or_else(Style::new, |color| mark_style(BYTE_BODY, color));
    Line::from(vec![
        Span::styled(format!("{:08X}", base.get() + finding.offset), style),
        Span::raw(format!(
            " {:>5X}  {}",
            finding.len,
            escaped_text(&finding.listed())
        )),
    ])
}

/// The panel of a running analysis: what it showed so far, with the newest
/// rows at the bottom, and how far it is.
pub(super) fn render_run(frame: &mut Frame<'_>, base: FileOffset, news: &News, canceled: bool) {
    let Some(report) = news.report.as_ref().filter(|_| !canceled) else {
        let progress = news.progress.as_deref().unwrap_or_default();
        render::render_extension_run(frame, progress, canceled);
        return;
    };
    let area = frame.area();
    frame.render_widget(Block::default().style(BYTE_BODY), area);
    let viewing = !report.view.is_empty();
    let window = results_window(area, viewing);
    let (state, mut note) = window.state(["Esc stops and keeps these results".to_owned()]);
    let title = if viewing {
        Line::from(" Extensions ").centered()
    } else {
        finding_columns(&window)
    };
    let surface = window.render(frame, title, Line::from(state).centered());
    set_progress_close(surface.close);
    let body = surface.content;
    let count = if viewing {
        report.view.len()
    } else {
        report.findings.len()
    };
    let first = count.saturating_sub(body.height.into());
    for index in first..count {
        let line = if viewing {
            view_line(base, &report.view[index], 0, None)
        } else {
            finding_line(base, &report.findings[index], true)
        };
        render_result_row(frame, body, index - first, line, ROW);
    }
    let said = [news.progress.as_deref(), report.message.as_deref()];
    note.splice(0..0, said.into_iter().flatten().map(escaped_text));
    window.note(frame, &note.join(" | "));
}

/// The selected part of the selected row: the colors of the current byte in
/// HIEW's Hex.
const PART: Style = render::SEARCH_HIT;

/// Colors that are readable on the background of the rows.
fn role_style(role: RowStyle) -> Style {
    Style::new().fg(match role {
        RowStyle::Heading => Color::Black,
        RowStyle::Dim => Color::DarkGray,
        RowStyle::Good => Color::White,
        RowStyle::Warning => Color::Magenta,
        RowStyle::Error => Color::Red,
    })
}

/// The `.hxe` files of a directory, sorted by name.
fn artifact_paths(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(escaped_text(&format!("Extension directory: {error}"))),
    };
    let mut paths = Vec::new();
    for (count, entry) in entries.enumerate() {
        if count == MAX_DIRECTORY_ENTRIES {
            return Err(format!(
                "Extension directory has more than {MAX_DIRECTORY_ENTRIES} entries"
            ));
        }
        let path = entry
            .map_err(|error| escaped_text(&format!("Extension directory: {error}")))?
            .path();
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("hxe"))
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}
