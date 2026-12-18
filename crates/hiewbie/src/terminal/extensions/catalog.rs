//! The F11 catalog in HIEW 8.63's window, with HIEW's keys over it: F5
//! Hidden, F6 Info, F9 Unload and F10 Load (F11-01 to F11-05 in the UX
//! register). The rows stay hiewbie's: bundled commands, local extensions,
//! files that did not load, and HEM modules.

use std::path::{Path, PathBuf};

use hiewbie_core::ByteSource;
use hiewbie_core::extensions::{BUNDLED, Decision, Entry, Permission};
use hiewbie_hem::abi::flag;
use hiewbie_hem::wire;
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Margin, Rect},
    style::Color,
    text::Line,
    widgets::Paragraph,
};

use super::super::modal_keys::Binding;
use super::super::render::{self, FOCUSED_ROW, HEADER, PANEL, row};
use super::super::{Ui, escaped_text, is_control_char};
use super::{Entries, ExtensionAction, ExtensionPicker};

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
            .documented("Load a binary .hxe extension from a path"),
        Binding::new(3, "Follow", ExtensionAction::Follow).documented(
            "Run the selected extension again as the cursor moves and mark its findings; F3 again stops it",
        ),
        Binding::new(4, "Rescan", ExtensionAction::Rescan)
            .documented("Reload the .hxe files in the extension directory and read the HEM folder again"),
        Binding::new(5, "Hidden", ExtensionAction::Hidden)
            .documented("Show or hide the entries that are not loaded"),
        Binding::new(6, "Info", ExtensionAction::Info).documented(
            "Show what is known about the selected entry; F8 there forgets saved decisions",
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
        frame.render_widget(
            Paragraph::new(format!("{bullet}  {}", name(entries, *entry))).style(style),
            row(body, (index - first) as u16),
        );
    }
    if footer > 0 {
        let lines = [
            divider(hidden, usize::from(body.width)),
            picker
                .error
                .clone()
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
    /// What the last F8 did.
    pub(super) note: Option<String>,
}

impl Info {
    pub(super) fn keys(&self) -> Vec<Binding<ExtensionAction>> {
        let mut keys = vec![Binding::help_key(ExtensionAction::Help)];
        if self.forget.is_some() && !self.confirming {
            keys.push(
                Binding::new(8, "Forget", ExtensionAction::Forget).documented(
                    "Ask, then remove the saved decisions and private data of this extension",
                ),
            );
        }
        keys
    }

    fn status(&self) -> Option<&str> {
        if self.confirming {
            Some("Y forgets the saved decisions and data | Esc keeps them")
        } else if let Some(note) = &self.note {
            Some(note)
        } else if self.forget.is_some() {
            Some("F8 forgets the saved decisions and data")
        } else {
            None
        }
    }

    /// A centered gray box 66 cells wide over the list, its height from the
    /// lines, as in HIEW.
    fn render(&self, frame: &mut Frame<'_>, area: Rect) {
        let width = INFO_WIDTH.min(area.width);
        let room = usize::from(width.saturating_sub(8)).max(1);
        let mut lines: Vec<String> = self
            .lines
            .iter()
            .flat_map(|line| wrap(line, room))
            .collect();
        if let Some(status) = self.status() {
            lines.extend(wrap(status, room));
        }
        let height = u16::try_from(lines.len() + 4).unwrap_or(u16::MAX);
        let surface = render::dialog_surface_layout(
            frame,
            area,
            width,
            height,
            Line::from(self.title.clone()).centered(),
            PANEL,
        );
        let body = surface.content.inner(Margin::new(1, 0));
        for (index, line) in lines.into_iter().take(usize::from(body.height)).enumerate() {
            frame.render_widget(Paragraph::new(line).style(PANEL), row(body, index as u16));
        }
    }
}

/// Break a line at spaces to fit `room` cells; a longer word is cut.
fn wrap(line: &str, room: usize) -> Vec<String> {
    if line.chars().count() <= room {
        return vec![line.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in line.split(' ') {
        let needed =
            current.chars().count() + usize::from(!current.is_empty()) + word.chars().count();
        if !current.is_empty() && needed > room {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
        while current.chars().count() > room {
            let rest: String = current.chars().skip(room).collect();
            current = current.chars().take(room).collect();
            lines.push(std::mem::replace(&mut current, rest));
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn labeled(label: &str, value: impl std::fmt::Display) -> String {
    format!("{label:<LABEL$}{value}")
}

/// The registration rows of HIEW 8.63's Info, in its order and words: the
/// three about lines, the versions, the modes, the file kinds and the gate.
/// HIEW names no kind for the TE bits, and a module that registered no mode
/// or kind leaves the row empty.
fn registration_lines(module: &wire::Module) -> Vec<String> {
    const MODES: [(u32, &str); 3] = [
        (flag::TEXT, "Text"),
        (flag::HEX, "Hex"),
        (flag::CODE, "Code"),
    ];
    const KINDS: [(u32, &str); 12] = [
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
    ];
    let named = |names: &[(u32, &'static str)]| {
        names
            .iter()
            .filter(|(bit, _)| module.flags & bit != 0)
            .map(|(_, name)| *name)
            .collect::<Vec<_>>()
    };
    let mut modes = named(&MODES);
    if module.flags & flag::MARKED_BLOCK != 0 {
        modes.push("(Block Only)");
    }
    let mut lines: Vec<String> = module.about.iter().map(|line| escaped_text(line)).collect();
    lines.push(labeled(
        "Hem Version:",
        format_args!(
            "{}.{:02}   SDK Version: {}.{:02}",
            module.version.0, module.version.1, module.sdk.0, module.sdk.1
        ),
    ));
    lines.push(labeled("Mode(s):", modes.join("  ")).trim_end().to_owned());
    lines.push(
        labeled("Type(s):", named(&KINDS).join(" "))
            .trim_end()
            .to_owned(),
    );
    lines.push(labeled(
        "Hem2HemGate:",
        if module.hem2hem { "Present" } else { "none" },
    ));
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
            info.confirming = false;
            let yes = matches!(key.code, KeyCode::Char('y' | 'Y'))
                && (key.modifiers - KeyModifiers::SHIFT).is_empty();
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
        let (title, lines) = match row {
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
            Row::Hem(index) => {
                let module = &self.hem.files[index];
                let state = if self.hem.loaded(index) {
                    "loaded"
                } else if self.hem.offered(index) {
                    "unloaded with F9; F10 loads it again"
                } else {
                    "cannot run here"
                };
                let registration = self.hem.registration(&module.path);
                let mut lines = vec![escaped_text(&module.path.display().to_string())];
                lines.extend(registration.map(registration_lines).unwrap_or_default());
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
                lines.push(labeled("State:", state));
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
        Info {
            title: escaped_text(&title),
            lines,
            forget,
            confirming: false,
            note: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn info_lines_wrap_at_spaces_and_cut_long_words() {
        assert_eq!(wrap("short", 10), ["short"]);
        assert_eq!(wrap("one two three four", 9), ["one two", "three", "four"]);
        assert_eq!(wrap("abcdefghijkl", 5), ["abcde", "fghij", "kl"]);
    }
}
