//! The F11 catalog in HIEW 8.63's window, with HIEW's keys over it: F5
//! Hidden, F6 Info, F9 Unload and F10 Load (F11-01 to F11-05 in the UX
//! register). The rows stay hiewbie's: bundled commands, local extensions,
//! files that did not load, and HEM modules.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use hiewbie_core::ByteSource;
use hiewbie_core::extensions::{BUNDLED, Decision, Entry, Permission};
use hiewbie_hem::abi::flag;
use hiewbie_hem::wire::{self, Dep};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent},
    layout::{Margin, Rect},
    style::Color,
    text::Line,
    widgets::Paragraph,
};
use unicode_segmentation::UnicodeSegmentation;

use super::super::hem::ModuleFacts;
use super::super::modal_keys::Binding;
use super::super::render::{self, FOCUSED_ROW, HEADER, PANEL, row};
use super::super::{Ui, escaped_text, is_control_char, save};
pub(super) use super::Entries;
use super::{ExtensionAction, ExtensionPicker};

/// HIEW's catalog window is 70 cells wide at every terminal width.
const WIDTH: u16 = 70;
/// HIEW's Info box is 66 cells wide.
const INFO_WIDTH: u16 = 66;
/// The divider, the description of the selection and the HEM line.
const FOOTER_ROWS: u16 = 3;
/// Labels in Info line up after this many cells, as in HIEW.
const LABEL: usize = 13;

const NOTHING: &str = "No entry is selected";
const BUNDLED_STAYS: &str = "Bundled extensions cannot be unloaded";
const ALREADY_LOADED: &str = "The selected entry is loaded";
const NOT_LOADED: &str = "The selected entry is not loaded";
const NO_PATH: &str = "Its file is not known; F2 loads it from a path";
const NOT_A_FILE: &str = "This entry is not an extension file";
const HEM_UNAVAILABLE: &str = "This HEM module cannot run here";

/// The bundled commands come first in the catalog and in the list.
pub(super) const BUNDLED_ROWS: usize = BUNDLED.len();

/// One row of the list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in super::super) enum Row {
    /// A bundled command or a loaded local extension, by catalog index.
    Catalog(usize),
    /// A local extension that F9 unloaded.
    Unloaded(usize),
    /// A problem from the extension directory, such as a file that did not
    /// load.
    Failure(usize),
    /// A file in the HEM folder.
    Hem(usize),
    /// A native shared library explicitly added with F2.
    Native(usize),
}

/// A local extension that F9 unloaded. Its row stays without a bullet.
pub(in super::super) struct Unloaded {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) path: Option<PathBuf>,
    /// It came from the extension directory, so F4 loads it again.
    pub(super) discovered: bool,
}

/// What the selected row allows.
#[derive(Clone, Copy, Debug)]
pub(in super::super) struct RowState {
    /// The catalog index of the selected row.
    pub(super) catalog: Option<usize>,
    /// Why F9 does nothing, or `None` when it unloads.
    unload: Option<&'static str>,
    /// Why F10 does nothing, or `None` when it loads.
    load: Option<&'static str>,
}

impl Default for RowState {
    fn default() -> Self {
        Self {
            catalog: None,
            unload: Some(NOTHING),
            load: Some(NOTHING),
        }
    }
}

/// The rows in order: bundled commands, local extensions in the order they
/// first appeared, then problems and HEM modules. Files that did not load
/// and modules that cannot run here show only with F5 Hidden.
pub(super) fn rows(entries: &Entries<'_>, hidden: bool) -> Vec<Row> {
    let Entries {
        catalog,
        discovery,
        hem,
        ..
    } = entries;
    let local = BUNDLED.len().min(catalog.len())..catalog.len();
    let mut rows: Vec<Row> = (0..local.start).map(Row::Catalog).collect();
    let mut shown = vec![false; catalog.len()];
    for id in &discovery.order {
        if let Some(index) = local
            .clone()
            .find(|&index| catalog.id(index) == Some(id.as_str()))
        {
            shown[index] = true;
            rows.push(Row::Catalog(index));
        } else if let Some(index) = discovery
            .unloaded
            .iter()
            .position(|unloaded| &unloaded.id == id)
        {
            rows.push(Row::Unloaded(index));
        }
    }
    rows.extend(local.filter(|&index| !shown[index]).map(Row::Catalog));
    // A problem that is not a file, such as an unreadable directory, always
    // shows: nothing else would tell about it.
    rows.extend(
        (0..discovery.failures.len())
            .filter(|&index| {
                hidden
                    || discovery
                        .failure_paths
                        .get(index)
                        .is_none_or(Option::is_none)
            })
            .map(Row::Failure),
    );
    rows.extend(
        (0..hem.len())
            .filter(|&index| hidden || hem.offered(index))
            .map(Row::Hem),
    );
    rows.extend(
        discovery
            .native
            .iter()
            .enumerate()
            .filter(|(_, module)| hidden || module.offered)
            .map(|(index, _)| Row::Native(index)),
    );
    rows
}

pub(super) fn row_state(entries: &Entries<'_>, row: Option<Row>) -> RowState {
    let Some(row) = row else {
        return RowState::default();
    };
    let (catalog, unload, load) = match row {
        Row::Catalog(index) => (
            Some(index),
            (index < BUNDLED.len()).then_some(BUNDLED_STAYS),
            Some(ALREADY_LOADED),
        ),
        Row::Unloaded(index) => (
            None,
            Some(NOT_LOADED),
            entries
                .discovery
                .unloaded
                .get(index)
                .is_none_or(|unloaded| unloaded.path.is_none())
                .then_some(NO_PATH),
        ),
        Row::Failure(index) => (
            None,
            Some(NOT_LOADED),
            entries
                .discovery
                .failure_paths
                .get(index)
                .is_none_or(Option::is_none)
                .then_some(NOT_A_FILE),
        ),
        Row::Hem(index) if entries.hem.loaded(index) => (None, None, Some(ALREADY_LOADED)),
        Row::Hem(index) => (
            None,
            Some(NOT_LOADED),
            (!entries.hem.offered(index)).then_some(HEM_UNAVAILABLE),
        ),
        Row::Native(index) if entries.discovery.native[index].offered => {
            (None, None, Some(ALREADY_LOADED))
        }
        Row::Native(_) => (None, Some(NOT_LOADED), None),
    };
    RowState {
        catalog,
        unload,
        load,
    }
}

/// HIEW's F5 Hidden, F6 Info, F9 Unload, F10 Load and F11 Hem, with
/// hiewbie's F2 path, F3 Follow and F4 Rescan where HIEW leaves the slots
/// empty.
pub(super) fn list_keys(state: &RowState) -> Vec<Binding<ExtensionAction>> {
    vec![
        Binding::help_key(ExtensionAction::Help),
        Binding::new(2, "Path", ExtensionAction::Load)
            .documented("Load an .hxe file or add a native library"),
        Binding::new(3, "Follow", ExtensionAction::Follow).documented(
            "Run the selected extension again as the cursor moves and mark its findings; F3 again stops it",
        ),
        Binding::new(4, "Rescan", ExtensionAction::Rescan)
            .documented("Reload the .hxe files in the extension directory and read the HEM folder again"),
        Binding::new(5, "Hidden", ExtensionAction::Hidden)
            .documented("Show or hide the entries that are not loaded"),
        Binding::new(6, "Info", ExtensionAction::Info).documented(
            "Show what is known about the selected entry; a HEM module loads for its registration after consent; F8 there forgets saved decisions",
        ),
        Binding::new(9, "Unload", ExtensionAction::Unload)
            .documented("Unload the selected extension or HEM module; its row stays without a bullet")
            .disabled_if(state.unload.is_some(), reason(state.unload)),
        Binding::new(10, "Load", ExtensionAction::LoadSelected)
            .documented("Load the selected entry that is not loaded")
            .disabled_if(state.load.is_some(), reason(state.load)),
        Binding::new(11, "Hem", ExtensionAction::Run)
            .documented("Run the selected entry, as Enter does"),
    ]
}

const fn reason(reason: Option<&'static str>) -> &'static str {
    match reason {
        Some(reason) => reason,
        None => "",
    }
}

fn loaded(entries: &Entries<'_>, row: Row) -> bool {
    match row {
        Row::Catalog(_) => true,
        Row::Unloaded(_) | Row::Failure(_) => false,
        Row::Hem(index) => entries.hem.loaded(index),
        Row::Native(index) => entries.discovery.native[index].offered,
    }
}

fn name(entries: &Entries<'_>, row: Row) -> String {
    match row {
        Row::Catalog(index) => entries
            .catalog
            .entry(index)
            .map(|entry| escaped_text(entry.name()))
            .unwrap_or_default(),
        Row::Unloaded(index) => entries
            .discovery
            .unloaded
            .get(index)
            .map(|unloaded| escaped_text(&unloaded.name))
            .unwrap_or_default(),
        Row::Failure(index) => entries
            .discovery
            .failures
            .get(index)
            .map(|(file, _)| format!("{file} (not loaded)"))
            .unwrap_or_default(),
        Row::Hem(index) => entries
            .hem
            .files
            .get(index)
            .map(|module| {
                format!(
                    "{} (HEM · {})",
                    module.file,
                    module.availability.row_label()
                )
            })
            .unwrap_or_default(),
        Row::Native(index) => format!(
            "{} (Native SDK)",
            escaped_text(&entries.discovery.native[index].name())
        ),
    }
}

/// The decisions about an analysis that the user made or saved.
fn decisions(
    entries: &Entries<'_>,
    manifest: &hiewbie_core::extensions::AnalysisManifest,
) -> String {
    let grants = entries.grants;
    let mut parts = Vec::new();
    match (manifest.edits, grants.decision(manifest, Permission::Edits)) {
        (None, _) => {}
        (Some(edits), None) => parts.push(edits.description().to_owned()),
        (Some(_), Some(Decision::Allow)) if grants.is_saved(manifest, Permission::Edits) => {
            parts.push("edits always allowed".into());
        }
        (Some(_), Some(Decision::Deny)) if grants.is_saved(manifest, Permission::Edits) => {
            parts.push("edits never allowed".into());
        }
        (Some(_), Some(Decision::Allow)) => parts.push("edits allowed".into()),
        (Some(_), Some(Decision::Deny)) => parts.push("edits denied".into()),
    }
    match grants.requests(manifest) {
        None => {}
        Some(Decision::Allow) => parts.push("requests allowed".into()),
        Some(Decision::Deny) => parts.push("requests denied".into()),
    }
    match grants.programs(manifest).next() {
        None => {}
        Some((.., Decision::Allow)) => parts.push("a program is allowed".into()),
        Some((.., Decision::Deny)) => parts.push("a program is denied".into()),
    }
    parts.join(" · ")
}

/// The description line of the selected row.
fn detail(entries: &Entries<'_>, row: Option<Row>) -> Option<String> {
    match row? {
        Row::Catalog(index) => match entries.catalog.entry(index)? {
            Entry::Analysis(manifest) => {
                let mut parts = vec![manifest.input.description().to_owned()];
                let decided = decisions(entries, manifest);
                if !decided.is_empty() {
                    parts.push(decided);
                }
                let traits = manifest.traits();
                let traits = traits.trim_start_matches(" · ");
                if !traits.is_empty() {
                    parts.push(traits.to_owned());
                }
                if entries.following == Some(manifest.id.as_str()) {
                    parts.push("follows the cursor".into());
                }
                parts.push(format!("v{}", manifest.version));
                Some(parts.join(" · "))
            }
            entry => Some(entry.description().to_owned()),
        },
        Row::Unloaded(_) => Some("Unloaded; F10 loads it again".into()),
        Row::Failure(index) => entries
            .discovery
            .failures
            .get(index)
            .map(|(_, error)| error.clone()),
        Row::Hem(index) => entries.hem.detail(index),
        Row::Native(index) => {
            let module = &entries.discovery.native[index];
            Some(if module.offered {
                module
                    .last_result
                    .clone()
                    .unwrap_or_else(|| "Enter asks to run native code".into())
            } else {
                "Unloaded. F10 loads it again".into()
            })
        }
    }
}

/// How many rows F5 would add, or `None` while F5 shows them.
fn rows_hidden(entries: &Entries<'_>, shown: &[Row], hidden: bool) -> Option<usize> {
    (!hidden).then(|| rows(entries, true).len().saturating_sub(shown.len()))
}

/// The line above the description, with what F5 would change.
fn divider(hidden: Option<usize>, width: usize) -> String {
    let note = match hidden {
        Some(0) => String::new(),
        Some(1) => " 1 hidden; F5 shows it ".to_owned(),
        Some(count) => format!(" {count} hidden; F5 shows them "),
        None => " F5 hides what is not loaded ".to_owned(),
    };
    let count = note.chars().count();
    if count == 0 || count + 4 > width {
        return "─".repeat(width);
    }
    let left = (width - count) / 2;
    format!(
        "{}{note}{}",
        "─".repeat(left),
        "─".repeat(width - count - left)
    )
}

/// A catalog message has one row. Keep whole graphemes and make a cut visible.
fn fit_note(note: &str, room: usize) -> String {
    if room == 0 {
        return String::new();
    }
    if Line::raw(note).width() <= room {
        return note.to_owned();
    }
    let mut fitted = String::new();
    let mut used = 0;
    for cluster in note.graphemes(true) {
        used += Line::raw(cluster).width();
        if used >= room {
            break;
        }
        fitted.push_str(cluster);
    }
    fitted.push('…');
    fitted
}

/// Prefer the name in the selected row to a long registration title. Reserve
/// the space for the result first, even if the filename itself must be cut.
fn hem_note(note: &str, file: &str, title: Option<&str>, room: usize) -> String {
    let Some(outcome) = [Some(file), title]
        .into_iter()
        .flatten()
        .find_map(|name| note.strip_prefix(name)?.strip_prefix(": "))
    else {
        return fit_note(note, room);
    };
    let mut result = format!(": {outcome}");
    if Line::raw(file).width() + Line::raw(result.as_str()).width() > room
        && let Some(reason) = outcome.strip_suffix("; the document is unchanged")
    {
        result = match reason.strip_prefix("the module ") {
            Some(action) => format!(" {action}. No changes."),
            None => format!(": {reason}. No changes."),
        };
    }
    let reserved = Line::raw(result.as_str()).width();
    if reserved >= room {
        return fit_note(&format!("…{result}"), room);
    }
    let mut label = fit_note(file, room - reserved);
    label.push_str(&result);
    label
}

fn message(entries: &Entries<'_>, row: Option<Row>, note: &str, room: usize) -> String {
    if Line::raw(note).width() <= room {
        return note.to_owned();
    }
    if let Some(Row::Hem(index)) = row
        && let Some(module) = entries.hem.files.get(index)
    {
        let title = entries
            .hem
            .registration(&module.path)
            .map(|m| m.name.as_str());
        return hem_note(note, &module.file, title, room);
    }
    fit_note(note, room)
}

/// The directory in the bottom frame, cut at the left to fit.
fn directory_label(entries: &Entries<'_>, room: usize) -> String {
    let Some(directory) = entries
        .directory
        .or(entries.hem.directory.as_deref())
        .map(|path| escaped_text(&path.display().to_string()))
    else {
        return String::new();
    };
    let count = directory.chars().count();
    if count <= room {
        return directory;
    }
    let keep = room.saturating_sub(1);
    let tail: String = directory.chars().skip(count - keep).collect();
    format!("…{tail}")
}

/// Draw the list in HIEW's window: 70 cells wide, from the third row to
/// four rows above the bottom, cyan, with a bullet before each loaded entry
/// and the directory in the bottom frame. The bottom rows of the frame keep
/// hiewbie's description of the selection and the HEM line.
pub(super) fn render(
    picker: &mut ExtensionPicker,
    frame: &mut Frame<'_>,
    area: Rect,
    entries: &Entries<'_>,
) {
    let rows = rows(entries, picker.hidden);
    let (letters, _) = entries.discovery.letters.assign(entries);
    let hidden = rows_hidden(entries, &rows, picker.hidden);
    picker.selected = picker.selected.min(rows.len().saturating_sub(1));
    let selected = rows.get(picker.selected).copied();
    picker.list = row_state(entries, selected);
    let width = WIDTH.min(area.width);
    let room = usize::from(width.saturating_sub(8));
    // HIEW leaves two rows above and below; a small terminal keeps a few
    // rows of the list.
    let height = area.height.saturating_sub(4).max(area.height.min(7));
    let surface = render::centered_table(
        frame,
        area,
        width,
        height,
        Line::from(" Extensions ").centered(),
        Line::from(directory_label(entries, room)).centered(),
    );
    let body = surface.content;
    let footer = if body.height > FOOTER_ROWS + 1 {
        FOOTER_ROWS
    } else {
        0
    };
    let list_height = body.height - footer;
    let height = usize::from(list_height);
    let first = picker.selected.saturating_sub(height.saturating_sub(1));
    picker.pointer.frame(
        Rect {
            height: list_height,
            ..body
        },
        first,
        rows.len(),
        surface.close,
    );
    for (index, entry) in rows.iter().enumerate().skip(first).take(height) {
        let style = if index == picker.selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        let bullet = if loaded(entries, *entry) { '•' } else { ' ' };
        let letter = letters
            .iter()
            .find_map(|(row, letter)| (row == entry).then_some(*letter))
            .unwrap_or(' ');
        frame.render_widget(
            Paragraph::new(format!("{bullet}{letter} {}", name(entries, *entry))).style(style),
            row(body, (index - first) as u16),
        );
    }
    if footer > 0 {
        let lines = [
            divider(hidden, usize::from(body.width)),
            picker
                .error
                .as_deref()
                .map(|note| message(entries, selected, note, usize::from(body.width)))
                .or_else(|| detail(entries, selected))
                .unwrap_or_default(),
            entries.hem.status(),
        ];
        for (index, line) in lines.into_iter().enumerate() {
            frame.render_widget(
                Paragraph::new(line).style(HEADER),
                row(body, list_height + index as u16),
            );
        }
    }
    if let Some(info) = &picker.info {
        info.render(frame, area);
    }
}

/// The read-only F6 box: what hiewbie knows about one entry, as HIEW's Info
/// tells about a module. F8 in it asks before it forgets the saved decisions
/// and private data of an analysis extension.
pub(in super::super) struct Info {
    title: String,
    lines: Vec<String>,
    /// The catalog index of the analysis that F8 forgets.
    pub(super) forget: Option<usize>,
    /// F8 asked; Y forgets and any other key keeps.
    pub(super) confirming: bool,
    /// What the last F8 did, or why a HEM module shows no registration.
    pub(super) note: Option<String>,
    /// The first wrapped line shown. A box taller than the screen scrolls.
    scroll: Cell<usize>,
    /// The largest useful `scroll` at the last drawn size.
    max_scroll: Cell<usize>,
    /// The lines that one page shows at the last drawn size.
    page: Cell<usize>,
}

impl Info {
    pub(super) fn new(title: String, lines: Vec<String>) -> Self {
        Self {
            title,
            lines,
            forget: None,
            confirming: false,
            note: None,
            scroll: Cell::new(0),
            max_scroll: Cell::new(0),
            page: Cell::new(0),
        }
    }

    /// Moves a box taller than the screen. Returns whether the key scrolls.
    pub(super) fn scroll_key(&self, key: KeyEvent) -> bool {
        let page = self.page.get().max(1);
        let scroll = self.scroll.get();
        let next = match key.code {
            KeyCode::Up => scroll.saturating_sub(1),
            KeyCode::Down => scroll.saturating_add(1),
            KeyCode::PageUp => scroll.saturating_sub(page),
            KeyCode::PageDown => scroll.saturating_add(page),
            KeyCode::Home => 0,
            KeyCode::End => usize::MAX,
            _ => return false,
        };
        self.scroll.set(next.min(self.max_scroll.get()));
        true
    }

    pub(super) fn keys(&self) -> Vec<Binding<ExtensionAction>> {
        let mut keys = vec![Binding::help_key(ExtensionAction::Help)];
        if self.confirming {
            return Vec::new();
        }
        if self.forget.is_some() {
            keys.push(
                Binding::new(8, "Forget", ExtensionAction::Forget).documented(
                    "Ask, then remove the saved decisions and private data of this extension",
                ),
            );
        }
        keys
    }

    /// A centered gray box 66 cells wide over the list, its height from the
    /// lines, as in HIEW. A value too long for its row continues under the
    /// value on the next rows. A box taller than the screen keeps its last
    /// row for the position and scrolls with Up, Down, PgUp, PgDn, Home and
    /// End; HIEW's box cannot grow past its frame.
    fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let width = INFO_WIDTH.min(area.width);
        let room = usize::from(width.saturating_sub(8)).max(1);
        let lines: Vec<String> = self
            .lines
            .iter()
            .flat_map(|line| wrap_value(line, room))
            .collect();
        let status: Vec<String> = self
            .note
            .as_deref()
            .map(|note| wrap(note, room))
            .unwrap_or_default();
        let height = u16::try_from(lines.len() + status.len() + 4).unwrap_or(u16::MAX);
        let surface = render::dialog_surface_layout(
            frame,
            area,
            width,
            height,
            Line::from(self.title.clone()).centered(),
            PANEL,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        let rows = usize::from(body.height);
        let mut shown: Vec<String> = if lines.len() + status.len() <= rows {
            self.scroll.set(0);
            self.max_scroll.set(0);
            self.page.set(rows);
            lines.into_iter().chain(status).collect()
        } else {
            // The status and the position row stay; the lines scroll.
            let status: Vec<String> = status.into_iter().take(rows.saturating_sub(2)).collect();
            let page = rows.saturating_sub(status.len() + 1).max(1);
            let max_scroll = lines.len().saturating_sub(page);
            let scroll = self.scroll.get().min(max_scroll);
            self.scroll.set(scroll);
            self.max_scroll.set(max_scroll);
            self.page.set(page);
            let last = (scroll + page).min(lines.len());
            let mut shown: Vec<String> = lines[scroll..last].to_vec();
            shown.push(format!(
                "Rows {}-{last} of {}; ↑/↓ scroll",
                scroll + 1,
                lines.len()
            ));
            shown.extend(status);
            shown
        };
        shown.truncate(rows);
        for (index, line) in shown.into_iter().enumerate() {
            frame.render_widget(Paragraph::new(line).style(PANEL), row(body, index as u16));
        }
        if self.confirming {
            render::render_question(frame, area, &["Forget the saved decisions and data"]);
        }
    }
}

/// Where the value of a labeled Info row starts, or 0 for another row. A
/// label is a capitalized ASCII word or phrase ending in a colon and spaces.
fn value_column(line: &str) -> usize {
    let Some(colon) = line.find(": ") else {
        return 0;
    };
    let label = &line[..colon];
    if colon >= 20
        || !label.is_ascii()
        || !label.starts_with(|c: char| c.is_ascii_uppercase())
        || label.split(' ').count() > 3
    {
        return 0;
    }
    colon + 1 + line[colon + 1..].chars().take_while(|c| *c == ' ').count()
}

/// Break an Info row to fit `room` cells. The rows after the first of a
/// labeled row start under its value, so a long list such as Type(s) stays
/// inside the frame and keeps its column.
fn wrap_value(line: &str, room: usize) -> Vec<String> {
    let indent = value_column(line);
    if indent == 0 || indent * 2 > room || Line::raw(line).width() <= room {
        return wrap(line, room);
    }
    let Some(first) = wrap(line, room).into_iter().next() else {
        return Vec::new();
    };
    // The first row is a prefix of the line; the rest wraps again in the
    // narrower room under the value.
    let rest: String = line.chars().skip(first.chars().count()).collect();
    let rest = rest.trim_start_matches(' ');
    if rest.is_empty() {
        return vec![first];
    }
    let pad = " ".repeat(indent);
    let mut wrapped = vec![first];
    wrapped.extend(
        wrap(rest, room - indent)
            .into_iter()
            .map(|row| format!("{pad}{row}")),
    );
    wrapped
}

/// Break a line at spaces to fit the terminal. Split a longer word only
/// between graphemes, counting the cells the renderer will use.
fn wrap(line: &str, room: usize) -> Vec<String> {
    if room == 0 {
        return Vec::new();
    }
    if Line::raw(line).width() <= room {
        return vec![line.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut used = 0;
    for word in line.split(' ') {
        let width = Line::raw(word).width();
        if !current.is_empty() {
            if used + 1 + width > room {
                lines.push(std::mem::take(&mut current));
                used = 0;
            } else {
                current.push(' ');
                used += 1;
            }
        }
        if width <= room {
            current.push_str(word);
            used += width;
            continue;
        }
        for cluster in word.graphemes(true) {
            let cells = Line::raw(cluster).width();
            if !current.is_empty() && used + cells > room {
                lines.push(std::mem::take(&mut current));
                used = 0;
            }
            if cells > room {
                current.push('…');
                used = 1;
            } else {
                current.push_str(cluster);
                used += cells;
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// A labeled Info row. A label longer than HIEW's column keeps one space.
fn labeled(label: &str, value: impl std::fmt::Display) -> String {
    if label.chars().count() < LABEL {
        format!("{label:<LABEL$}{value}")
    } else {
        format!("{label} {value}")
    }
}

/// The registration rows of HIEW 8.63's Info, in its order and words: the
/// three about lines, the versions, the modes, the file kinds and the gate.
/// A module that registered no mode or kind leaves the row empty.
///
/// HIEW names no kind for the TE bits and writes the row past the frame
/// (F11-11). Here the TE bits take their SDK names, each bit that the SDK
/// does not define shows as its hexadecimal value, and Info wraps the row.
fn registration_lines(module: &wire::Module) -> Vec<String> {
    let mut lines: Vec<String> = module.about.iter().map(|line| escaped_text(line)).collect();
    lines.push(labeled(
        "Hem Version:",
        format_args!(
            "{}.{:02}   SDK Version: {}.{:02}",
            module.version.0, module.version.1, module.sdk.0, module.sdk.1
        ),
    ));
    lines.push(
        labeled("Mode(s):", modes(module.flags))
            .trim_end()
            .to_owned(),
    );
    lines.push(
        labeled("Type(s):", kinds(module.flags).join(" "))
            .trim_end()
            .to_owned(),
    );
    lines.push(labeled(
        "Hem2HemGate:",
        if module.hem2hem { "Present" } else { "none" },
    ));
    lines
}

/// The Mode(s) value: the view modes and HIEW's block note.
fn modes(flags: u32) -> String {
    const MODES: [(u32, &str); 3] = [
        (flag::TEXT, "Text"),
        (flag::HEX, "Hex"),
        (flag::CODE, "Code"),
    ];
    let mut modes: Vec<&str> = MODES
        .iter()
        .filter(|(bit, _)| flags & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    if flags & flag::MARKED_BLOCK != 0 {
        modes.push("(Block Only)");
    }
    modes.join("  ")
}

/// The Type(s) tokens: HIEW's names in HIEW's order, then the TE kinds of
/// SDK 0.52 and 0.53, then every other set bit outside the modes and the
/// block flag, as `0x` and eight hexadecimal digits.
fn kinds(flags: u32) -> Vec<String> {
    const KINDS: [(u32, &str); 14] = [
        (flag::DISK, "Disk"),
        (flag::FILE, "File"),
        (flag::NE, "NE"),
        (flag::LE, "LE"),
        (flag::LX, "LX"),
        (flag::PE, "PE"),
        (flag::PE64, "PE+"),
        (flag::NLM, "NLM"),
        (flag::ELF, "ELF"),
        (flag::ELF64, "E64"),
        (flag::MACHO, "MCH"),
        (flag::MACHO64, "M64"),
        (flag::TE, "TE"),
        (flag::TE64, "TE64"),
    ];
    let known = KINDS
        .iter()
        .fold(flag::MODE_MASK | flag::MARKED_BLOCK, |known, (bit, _)| {
            known | bit
        });
    let mut tokens: Vec<String> = KINDS
        .iter()
        .filter(|(bit, _)| flags & bit != 0)
        .map(|(_, name)| (*name).to_owned())
        .collect();
    tokens.extend(
        (0..32)
            .map(|shift| 1u32 << shift)
            .filter(|bit| flags & bit & !known != 0)
            .map(|bit| format!("0x{bit:08X}")),
    );
    tokens
}

/// The Direct execution row of a module that registered only a Hem2Hem gate.
const PEER_ONLY_RUN: &str = "unavailable (Hem2Hem-only module)";

/// DEP before any load has reported it: the native helper has not said, and
/// the portable runtime interprets x86, where DEP does not apply.
const DEP_BEFORE_LOAD: Dep = if cfg!(windows) {
    Dep::Unknown
} else {
    Dep::NotApplicable
};

/// The rows after the registration: where the module prefers to load and
/// where it last loaded (F11-08), the SDK memory counters of its last run
/// (F11-09) and data execution prevention as the helper reported it
/// (F11-10). A value the session does not know shows as N/A, never as zero.
fn diagnostic_lines(facts: Option<&ModuleFacts>, resident: bool) -> Vec<String> {
    const NA: &str = "N/A";
    let preferred = facts.and_then(|facts| facts.preferred_base);
    let dep = facts.and_then(|facts| facts.dep).unwrap_or(DEP_BEFORE_LOAD);
    // The portable runtime reports an address inside its x86 interpreter,
    // and says so with its DEP state; the row names it (F11-08).
    let address_label = if dep == Dep::NotApplicable {
        "Emulator load address:"
    } else {
        "Last load address:"
    };
    let loaded = facts
        .and_then(|facts| facts.registration.as_ref())
        .and_then(|module| module.load_address);
    let mut lines = vec![
        labeled(
            "Preferred base:",
            preferred.map_or_else(|| NA.to_owned(), |base| format!("{base:08X}")),
        ),
        // The helper that mapped it may have ended: say so with the address.
        labeled(
            address_label,
            loaded.map_or_else(
                || NA.to_owned(),
                |address| {
                    format!(
                        "{address:08X} ({})",
                        if resident {
                            "its resident helper keeps it loaded"
                        } else {
                            "historical"
                        }
                    )
                },
            ),
        ),
    ];
    match facts.and_then(|facts| facts.memory) {
        Some(memory) => {
            lines.push(labeled(
                "Memory stat:",
                format_args!(
                    "balance {:+}, reallocs {}",
                    memory.balance(),
                    memory.reallocations
                ),
            ));
            lines.push(labeled(
                "SDK memory:",
                format_args!(
                    "allocs {}, frees {}, live blocks {} ({} bytes), peak {} bytes; \
                     HEM SDK calls only, not process memory",
                    memory.allocations,
                    memory.frees,
                    memory.live_blocks,
                    memory.live_bytes,
                    memory.peak_bytes
                ),
            ));
        }
        None => {
            lines.push(labeled("Memory stat:", NA));
            lines.push(labeled("SDK memory:", NA));
        }
    }
    lines.push(labeled("DEP:", dep.label()));
    lines
}

fn shown_path(path: Option<&Path>) -> String {
    path.map_or_else(
        || "No file is recorded for it".into(),
        |path| escaped_text(&path.display().to_string()),
    )
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn extension_entries(&self) -> Entries<'_> {
        Entries {
            catalog: &self.extensions,
            discovery: &self.extension_discovery,
            grants: &self.extension_grants,
            following: self
                .extension_follower
                .as_ref()
                .map(hiewbie_plugin::Follower::id),
            hem: &self.hem,
            directory: self.extension_directory.as_deref(),
        }
    }

    pub(super) fn catalog_rows(&self, hidden: bool) -> Vec<Row> {
        rows(&self.extension_entries(), hidden)
    }

    /// Note what the selected row allows before a frame, so that the bar,
    /// drawn before the list, dims the right keys.
    pub(in super::super) fn refresh_open_catalog(&mut self) {
        let listing = matches!(
            &self.dialog,
            Some(super::super::Dialog::Extensions(picker)) if picker.lists_catalog()
        );
        if listing && let Some(super::super::Dialog::Extensions(mut picker)) = self.dialog.take() {
            self.refresh_catalog_state(&mut picker);
            self.dialog = Some(super::super::Dialog::Extensions(picker));
        }
    }

    /// Clamp the selection to the rows and note what it allows, before a
    /// key is handled.
    pub(super) fn refresh_catalog_state(&self, picker: &mut ExtensionPicker) {
        let rows = self.catalog_rows(picker.hidden);
        picker.selected = picker.selected.min(rows.len().saturating_sub(1));
        picker.list = row_state(
            &self.extension_entries(),
            rows.get(picker.selected).copied(),
        );
    }

    pub(super) fn selected_catalog_row(&self, picker: &ExtensionPicker) -> Option<Row> {
        self.catalog_rows(picker.hidden)
            .get(picker.selected)
            .copied()
    }

    /// The position of the first HEM row in the open catalog.
    #[cfg(test)]
    pub(in super::super) fn first_module_row(&self) -> Option<usize> {
        let Some(super::super::Dialog::Extensions(picker)) = &self.dialog else {
            return None;
        };
        self.catalog_rows(picker.hidden)
            .iter()
            .position(|row| matches!(row, Row::Hem(_)))
    }

    /// Move the selection to a row, if it shows.
    pub(super) fn select_catalog_row(&self, picker: &mut ExtensionPicker, row: Row) {
        if let Some(index) = self
            .catalog_rows(picker.hidden)
            .iter()
            .position(|shown| *shown == row)
        {
            picker.selected = index;
        }
    }

    /// F5: show or hide the entries that are not loaded. The selection stays
    /// on its entry when that still shows.
    pub(super) fn toggle_hidden_entries(&self, picker: &mut ExtensionPicker) {
        let current = self.selected_catalog_row(picker);
        picker.hidden = !picker.hidden;
        if let Some(row) = current {
            self.select_catalog_row(picker, row);
        }
        self.refresh_catalog_state(picker);
    }

    /// F9: unload the selected extension or HEM module. The row stays in its
    /// place without a bullet, as in HIEW.
    pub(super) fn unload_catalog_row(
        &mut self,
        picker: &ExtensionPicker,
    ) -> Result<String, String> {
        match self.selected_catalog_row(picker).ok_or(NOTHING)? {
            Row::Catalog(index) => {
                let id = self.extensions.id(index).ok_or(NOTHING)?.to_owned();
                let path = self.extension_discovery.path(&id).map(Path::to_path_buf);
                let discovered = self.extension_discovery.loaded.contains(&id);
                let name = self.unload_extension(index)?;
                let discovery = &mut self.extension_discovery;
                if !discovery.order.contains(&id) {
                    discovery.order.push(id.clone());
                }
                discovery.unloaded.retain(|unloaded| unloaded.id != id);
                discovery.unloaded.push(Unloaded {
                    id,
                    name: name.clone(),
                    path,
                    discovered,
                });
                Ok(format!("Unloaded {name}; F10 loads it again"))
            }
            Row::Hem(index) => self.hem.unload(index),
            Row::Native(index) => {
                let module = &mut self.extension_discovery.native[index];
                module.offered = false;
                Ok(format!("Unloaded {}", escaped_text(&module.name())))
            }
            Row::Unloaded(_) | Row::Failure(_) => Err(NOT_LOADED.into()),
        }
    }

    /// F10: load the selected entry that is not loaded, from the file it
    /// came from. The selection stays on it.
    pub(super) fn load_catalog_row(
        &mut self,
        picker: &mut ExtensionPicker,
    ) -> Result<String, String> {
        let index = match self.selected_catalog_row(picker).ok_or(NOTHING)? {
            Row::Unloaded(position) => {
                let unloaded = &self.extension_discovery.unloaded[position];
                let path = unloaded.path.clone().ok_or(NO_PATH)?;
                let (id, discovered) = (unloaded.id.clone(), unloaded.discovered);
                let index = self.load_extension(&path)?;
                if discovered && !self.extension_discovery.loaded.contains(&id) {
                    self.extension_discovery.loaded.push(id);
                }
                index
            }
            Row::Failure(position) => {
                let path = self
                    .extension_discovery
                    .failure_paths
                    .get(position)
                    .cloned()
                    .flatten()
                    .ok_or(NOT_A_FILE)?;
                let index = self.load_extension(&path)?;
                let discovery = &mut self.extension_discovery;
                discovery.failures.remove(position);
                discovery.failure_paths.remove(position);
                if let Some(id) = self.extensions.id(index) {
                    self.extension_discovery.loaded.push(id.to_owned());
                }
                index
            }
            Row::Hem(index) => return self.hem.load(index),
            Row::Native(index) => {
                let module = &mut self.extension_discovery.native[index];
                module.offered = true;
                return Ok(format!("Loaded {}", escaped_text(&module.name())));
            }
            Row::Catalog(_) => return Err(ALREADY_LOADED.into()),
        };
        // Saved decisions outlive an unload, so the module finds them again.
        self.select_catalog_row(picker, Row::Catalog(index));
        let name = self
            .extensions
            .entry(index)
            .map(|entry| entry.name().to_owned())
            .unwrap_or_default();
        Ok(format!("Loaded {name}"))
    }

    /// A key while the Info box shows. Returns whether the function keys of
    /// the box handle it: F1 Help, and F8 Forget, which only asks.
    pub(super) fn info_key(&mut self, picker: &mut ExtensionPicker, key: KeyEvent) -> bool {
        let Some(info) = &mut picker.info else {
            return true;
        };
        if info.confirming {
            let Some(yes) = save::answer(key) else {
                return false;
            };
            info.confirming = false;
            let note = match (yes, info.forget) {
                (true, Some(index)) => self.forget_extension(index),
                _ => "Nothing was forgotten".into(),
            };
            if let Some(row) = self.selected_catalog_row(picker) {
                let mut info = self.catalog_info(row);
                info.note = Some(note);
                picker.info = Some(Box::new(info));
            }
            return false;
        }
        if key.modifiers.is_empty() && info.scroll_key(key) {
            return false;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Enter => {
                picker.info = None;
                false
            }
            _ if is_control_char(key, 'c') => {
                picker.info = None;
                false
            }
            KeyCode::F(1 | 8) => true,
            _ => is_control_char(key, 'g'),
        }
    }

    /// F6: what hiewbie knows about the selected entry.
    pub(super) fn catalog_info(&self, row: Row) -> Info {
        let entries = self.extension_entries();
        let mut forget = None;
        let (title, mut lines) = match row {
            Row::Catalog(index) => {
                let id = self.extensions.id(index).unwrap_or_default();
                let path = if index < BUNDLED.len() {
                    "Bundled with hiewbie".to_owned()
                } else {
                    shown_path(self.extension_discovery.path(id))
                };
                let last = || {
                    labeled(
                        "Last result:",
                        self.extension_discovery
                            .result(id)
                            .unwrap_or("Not run in this session"),
                    )
                };
                match self.extensions.entry(index) {
                    Some(Entry::Analysis(manifest)) => {
                        // Forget is offered where there can be something to forget.
                        forget = (manifest.storage || manifest.needs_decisions()).then_some(index);
                        let mut lines = vec![
                            path,
                            escaped_text(&format!(
                                "{} {} · {}",
                                manifest.name, manifest.version, manifest.id
                            )),
                        ];
                        lines.extend(manifest.help.first().map(|line| escaped_text(line)));
                        lines.push(String::new());
                        lines.push(labeled("Input:", manifest.input.description()));
                        let traits = manifest.traits();
                        let traits = traits.trim_start_matches(" · ");
                        lines.push(labeled(
                            "Traits:",
                            if traits.is_empty() { "none" } else { traits },
                        ));
                        let decided = decisions(&entries, manifest);
                        lines.push(labeled(
                            "Decisions:",
                            if decided.is_empty() {
                                "none needed".to_owned()
                            } else {
                                decided
                            },
                        ));
                        lines.push(labeled(
                            "Data:",
                            if manifest.storage {
                                "keeps private data"
                            } else {
                                "none"
                            },
                        ));
                        if entries.following == Some(manifest.id.as_str()) {
                            lines.push(labeled("Following:", "the cursor; F3 stops it"));
                        }
                        // The first half fits the box; it tells two builds apart.
                        let sha256: String = manifest.sha256_text().chars().take(32).collect();
                        lines.push(labeled("SHA-256:", format!("{sha256}…")));
                        lines.push(last());
                        (manifest.name.clone(), lines)
                    }
                    Some(Entry::Keys { map, on }) => (
                        map.name.clone(),
                        vec![
                            path,
                            escaped_text(&format!("{} · {id}", map.name)),
                            Entry::Keys { map, on }.description().to_owned(),
                            String::new(),
                            labeled("Kind:", "key map for Text and Hex edit"),
                            labeled("State:", if on { "on" } else { "off" }),
                        ],
                    ),
                    Some(entry @ Entry::Operation { name, .. }) => (
                        name.to_owned(),
                        vec![
                            path,
                            escaped_text(&format!("{name} · {id}")),
                            entry.description().to_owned(),
                            String::new(),
                            labeled("Kind:", "block operation"),
                            last(),
                        ],
                    ),
                    None => (String::new(), Vec::new()),
                }
            }
            Row::Unloaded(index) => {
                let unloaded = &self.extension_discovery.unloaded[index];
                (
                    unloaded.name.clone(),
                    vec![
                        shown_path(unloaded.path.as_deref()),
                        escaped_text(&format!("{} · {}", unloaded.name, unloaded.id)),
                        "Unloaded with F9; F10 loads it again".into(),
                        String::new(),
                        labeled(
                            "Last result:",
                            self.extension_discovery
                                .result(&unloaded.id)
                                .unwrap_or("Not run in this session"),
                        ),
                    ],
                )
            }
            Row::Failure(index) => {
                let (file, error) = &self.extension_discovery.failures[index];
                let path = self
                    .extension_discovery
                    .failure_paths
                    .get(index)
                    .and_then(Option::as_deref);
                (
                    file.clone(),
                    vec![
                        shown_path(path),
                        file.clone(),
                        error.clone(),
                        String::new(),
                        labeled("State:", "not loaded"),
                    ],
                )
            }
            Row::Native(index) => {
                let module = &entries.discovery.native[index];
                (
                    module.name(),
                    vec![
                        shown_path(Some(&module.path)),
                        labeled("Kind:", "Native SDK"),
                        "Each invocation requires explicit authorization.".into(),
                        labeled(
                            "Last result:",
                            module
                                .last_result
                                .as_deref()
                                .unwrap_or("Not run in this session"),
                        ),
                    ],
                )
            }
            Row::Hem(index) => {
                let module = &self.hem.files[index];
                // Discovery, the registration, residency and the last
                // result are separate facts: none of them says "loaded" for
                // a module whose helper ended or whose load was declined.
                let discovery = if self.hem.loaded(index) {
                    "offered"
                } else if self.hem.offered(index) {
                    "withdrawn with F9; F10 offers it again"
                } else {
                    "cannot run here"
                };
                let facts = self.hem.facts(&module.path);
                let registration = self.hem.registration(&module.path);
                let mut lines = vec![escaped_text(&module.path.display().to_string())];
                lines.extend(registration.map(registration_lines).unwrap_or_default());
                if registration.is_some() && facts.is_some_and(|facts| facts.peer_only) {
                    lines.push(labeled("Direct execution:", PEER_ONLY_RUN));
                }
                lines.extend(diagnostic_lines(facts, self.hem.is_resident(&module.path)));
                lines.push(format!(
                    "{} · HEM · {}",
                    module.file,
                    module.availability.row_label()
                ));
                lines.extend(self.hem.detail(index));
                // The registration rows already fill most of the box.
                if registration.is_none() {
                    lines.push(String::new());
                }
                lines.push(labeled("Discovery:", discovery));
                lines.push(labeled(
                    "Metadata:",
                    match (registration, facts) {
                        (Some(_), _) => "registered; cached until the file changes".into(),
                        // A decline or cancel after a failed load is newer:
                        // a load error clears the reason.
                        (
                            None,
                            Some(ModuleFacts {
                                withheld: Some(reason),
                                ..
                            }),
                        ) => format!("not retrieved: {reason}"),
                        (None, Some(facts)) if facts.load_error.is_some() => {
                            "not retrieved: the load failed".to_owned()
                        }
                        (None, _) => "not retrieved".to_owned(),
                    },
                ));
                lines.push(labeled(
                    "Resident:",
                    if self.hem.is_resident(&module.path) {
                        "yes, for a console hook"
                    } else {
                        "no"
                    },
                ));
                lines.push(match self.hem.load_error(&module.path) {
                    Some(error) => labeled("Load error:", escaped_text(error)),
                    None => labeled(
                        "Last result:",
                        self.hem
                            .result(&module.path)
                            .unwrap_or("Not run in this session"),
                    ),
                });
                // HIEW titles the box with the module's short name.
                let title = registration
                    .map(|registration| registration.short_name.clone())
                    .filter(|short_name| !short_name.trim().is_empty())
                    .unwrap_or_else(|| module.file.clone());
                (title, lines)
            }
        };
        // The detail of a HEM module names the missing helper already.
        if !matches!(row, Row::Hem(_))
            && let Some(problem) = self.hem.helper_problem()
        {
            lines.push(labeled("HEM helper:", problem));
        }
        let mut info = Info::new(escaped_text(&title), lines);
        info.forget = forget;
        info
    }

    /// Opens Info for a HEM module once an Info load ended, or when the user
    /// declined or canceled it; `note` says why it shows no registration.
    pub(in super::super) fn show_hem_info(&mut self, module: &Path, note: Option<String>) {
        let Some(index) = self.hem.files.iter().position(|file| file.path == module) else {
            return;
        };
        let mut info = self.catalog_info(Row::Hem(index));
        info.note = note;
        if let Some(super::super::Dialog::Extensions(picker)) = &mut self.dialog {
            picker.hem = None;
            picker.info = Some(Box::new(info));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{diagnostic_lines, fit_note, hem_note, kinds, modes, wrap, wrap_value};
    use crate::terminal::hem::ModuleFacts;
    use hiewbie_hem::abi::flag;
    use hiewbie_hem::wire::{Dep, Module};

    #[test]
    fn a_cut_note_marks_the_cut_and_keeps_the_outcome_before_the_name() {
        assert_eq!(fit_note("wide界", 6), "wide界");
        assert_eq!(fit_note("wide界x", 6), "wide…");
        assert_eq!(fit_note("e\u{301}abc", 2), "e\u{301}…");
        assert_eq!(fit_note("note", 1), "…");
        assert_eq!(fit_note("note", 0), "");
        assert_eq!(
            hem_note("long.hem: done", "long.hem", None, 10),
            "lon…: done"
        );
        assert_eq!(hem_note("m: file not found", "m", None, 8), "…: file…");
        assert_eq!(hem_note("another: note", "m", None, 8), "another…");
    }

    fn loaded_at(address: u32, dep: Dep) -> ModuleFacts {
        let mut facts = ModuleFacts::default();
        facts.registration = Some(Module {
            flags: 0,
            sdk: (0, 52),
            version: (1, 0),
            short_name: "m".into(),
            name: "m".into(),
            about: [String::new(), String::new(), String::new()],
            unload: false,
            hem2hem: false,
            load_address: Some(address),
            dep,
        });
        facts.dep = Some(dep);
        facts
    }

    /// The load address is historical once its helper ended, and the
    /// portable runtime's address is the emulator's (F11-08). DEP always has
    /// a row with the state the helper reported (F11-10).
    #[test]
    fn diagnostics_name_the_address_runtime_and_dep_state() {
        let rows = |facts: &ModuleFacts, resident: bool| {
            let lines = diagnostic_lines(Some(facts), resident);
            (lines[1].clone(), lines.last().unwrap().clone())
        };
        let native = loaded_at(0x2600_0000, Dep::DisabledForCompatibility);
        assert_eq!(
            rows(&native, false),
            (
                "Last load address: 26000000 (historical)".to_owned(),
                "DEP:         Disabled (legacy compatibility)".to_owned()
            )
        );
        assert_eq!(
            rows(&native, true).0,
            "Last load address: 26000000 (its resident helper keeps it loaded)"
        );
        assert_eq!(
            rows(&loaded_at(0x7535_0000, Dep::Enabled), false).1,
            "DEP:         Enabled"
        );
        assert_eq!(
            rows(&loaded_at(0x7535_0000, Dep::DisabledBySystem), false).1,
            "DEP:         Disabled (system policy)"
        );
        assert_eq!(
            rows(&loaded_at(0x00A1_6000, Dep::NotApplicable), false),
            (
                "Emulator load address: 00A16000 (historical)".to_owned(),
                "DEP:         N/A (emulated x86 execution)".to_owned()
            )
        );
        let mut failed = ModuleFacts::default();
        failed.dep = Some(Dep::Unknown);
        assert_eq!(
            rows(&failed, false),
            (
                "Last load address: N/A".to_owned(),
                "DEP:         Unknown".to_owned()
            )
        );
    }

    /// Each file kind the SDK defines has one name; the TE kinds take the
    /// SDK's. The modes and the block flag are not kinds.
    #[test]
    fn every_sdk_file_kind_has_one_name() {
        for (bit, name) in [
            (flag::DISK, "Disk"),
            (flag::FILE, "File"),
            (flag::NE, "NE"),
            (flag::LE, "LE"),
            (flag::LX, "LX"),
            (flag::PE, "PE"),
            (flag::NLM, "NLM"),
            (flag::ELF, "ELF"),
            (flag::PE64, "PE+"),
            (flag::ELF64, "E64"),
            (flag::MACHO, "MCH"),
            (flag::MACHO64, "M64"),
            (flag::TE, "TE"),
            (flag::TE64, "TE64"),
        ] {
            assert_eq!(kinds(bit), [name], "{bit:#x}");
        }
        for bit in [flag::TEXT, flag::HEX, flag::CODE, flag::MARKED_BLOCK] {
            assert!(kinds(bit).is_empty(), "{bit:#x}");
        }
        // The SDK's file mask is exactly the named kinds.
        assert_eq!(kinds(flag::FILE_MASK).len(), 14);
        assert!(
            kinds(flag::FILE_MASK)
                .iter()
                .all(|name| !name.starts_with("0x"))
        );
    }

    /// The Hashes module registers 0x3FFDF: every mode and every kind,
    /// in HIEW's order and then the TE kinds.
    #[test]
    fn the_hashes_mask_names_every_kind_in_hiews_order() {
        assert_eq!(
            kinds(0x0003_FFDF).join(" "),
            "Disk File NE LE LX PE PE+ NLM ELF E64 MCH M64 TE TE64"
        );
        assert_eq!(modes(0x0003_FFDF), "Text  Hex  Code");
    }

    /// A bit that the SDK does not define shows as its value, in order.
    #[test]
    fn undefined_bits_show_as_their_values() {
        assert_eq!(
            kinds(0x0000_0020 | 0x0004_0000 | 0x4000_0000 | flag::PE),
            ["PE", "0x00000020", "0x00040000", "0x40000000"]
        );
        let all = kinds(u32::MAX);
        assert_eq!(all.len(), 14 + 14, "{all:?}");
        assert_eq!(all[14], "0x00000020");
        assert_eq!(all.last().map(String::as_str), Some("0x40000000"));
        assert_eq!(modes(u32::MAX), "Text  Hex  Code  (Block Only)");
    }

    /// A labeled row continues under its value; another row wraps as before.
    #[test]
    fn labeled_rows_continue_under_their_value() {
        assert_eq!(
            wrap_value(
                "Type(s):     Disk File NE LE LX PE PE+ NLM ELF E64 MCH M64 TE TE64",
                58
            ),
            [
                "Type(s):     Disk File NE LE LX PE PE+ NLM ELF E64 MCH M64",
                "             TE TE64",
            ]
        );
        assert_eq!(
            wrap_value("Last load address: 10000000 (its helper has ended)", 40),
            [
                "Last load address: 10000000 (its helper",
                "                   has ended)",
            ]
        );
        // Not a label: a path, and a sentence with a colon late in it.
        assert_eq!(
            wrap_value("/tmp/one/two: three four", 12),
            wrap("/tmp/one/two: three four", 12)
        );
        assert_eq!(wrap_value("short: row", 58), ["short: row"]);
    }

    #[test]
    fn info_wraps_by_terminal_cells_without_splitting_graphemes() {
        assert_eq!(wrap("界界A", 4), ["界界", "A"]);
        assert_eq!(wrap("A界B", 2), ["A", "界", "B"]);
        assert_eq!(wrap("A界B", 1), ["A", "…", "B"]);
        assert!(wrap("界", 0).is_empty());
        assert_eq!(wrap("e\u{301}a界", 2), ["e\u{301}a", "界"]);
        assert_eq!(wrap("a 界界 b", 4), ["a", "界界", "b"]);
        assert_eq!(
            wrap_value("File: 界界界界", 12),
            ["File:", "      界界界", "      界"]
        );
    }

    #[test]
    fn info_lines_wrap_at_spaces_and_cut_long_words() {
        assert_eq!(wrap("short", 10), ["short"]);
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        assert_eq!(wrap("abcdefghijkl", 5), ["abcde", "fghij", "kl"]);
    }
}
