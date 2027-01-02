//! Original HEM modules in the F11 catalog.
//!
//! The rows come from the `Hem` folder next to the program. Windows x64 loads
//! a module as native code in its helper; other native hosts can use the
//! restricted portable interpreter when its helper is installed. The first run
//! of each file asks for a grant that names its SHA-256. The module's questions
//! become dialogs here, and what it proposes is reviewed when it returns: the
//! edit as one undo step, its names and comments with Keep.

use std::collections::VecDeque;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hiewbie_core::annotations::KeptFindings;
use hiewbie_core::extensions::ProposedEdit;
use hiewbie_core::formats::FileRange;
use hiewbie_core::{ByteSource, Command, DocumentRevision, ExtensionMark, FileNavigation};
use hiewbie_hem::abi::{self, Invocation, Modifiers, status};
use hiewbie_hem::imports;
use hiewbie_hem::portable::{self, EffectivePolicy, ResourcePolicy};
#[cfg(not(windows))]
use hiewbie_hem::qualification::{Qualification, QualifiedModule};
use hiewbie_hem::wire::{self, FromHelper, KeyRecord, Keys, MemoryStats, Reply, Request};
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Margin, Rect},
    style::{Color, Style},
    text::Line,
    widgets::Paragraph,
};
use sha2::{Digest, Sha256};

use super::field::TextField;
use super::list_scroll::ListScroll;
use super::modal_keys::NamedKey;
use super::render::{ERROR_PANEL, FOCUSED_ROW, PANEL, dialog_surface_layout, render_progress, row};
use super::{Ui, UiAction, escaped_text};
use crate::clipboard;
use crate::hem_output::pressable;
use crate::hem_run::{
    self, Event, FileCheck, FileStamp, Gateway, LoadingSession, Returned, Served, Session,
};
use crate::settings::hem_grants::{self, HemGrant, MAX_GRANTS};
use hiewbie_hem_editor::{Colored, Label};

/// Files examined in one scan of the module folder.
const MAX_FOLDER_ENTRIES: usize = 1024;
/// Aggregate bytes preflighted while one portable F11 catalog is scanned.
/// Entries beyond this UI-work budget cannot be verified for F11 availability.
#[cfg(not(windows))]
const MAX_CATALOG_BYTES: u64 = 64 * 1024 * 1024;
/// How long one step waits for the helper before the editor draws again.
const STEP: Duration = Duration::from_millis(20);
/// Lines of a message, window or menu that fit into the dialog.
const DIALOG_LINES: usize = 14;
/// Maximum visible HEM menu choices at the 80 by 30 reference size.
const MENU_LINES: usize = 22;
const HEM_MENU_PANEL: Style = Style::new().fg(Color::Black).bg(Color::Cyan);
const HEM_MENU_TEXT: Style = Style::new().fg(Color::Blue).bg(Color::Cyan);
/// IMAGE_FILE_MACHINE_I386.
const MACHINE_I386: u16 = 0x014C;
/// What a row of the consent dialog shows of the module path.
const PATH_COLUMNS: usize = 64;
/// Notes the review shows; the rest are counted.
const REVIEW_NOTES: usize = 4;
/// The width of the module dialog surface, borders and shadow included.
const DIALOG_COLUMNS: u16 = 76;
/// The most rows that one outcome, note or error takes in the review.
const WRAPPED_ROWS: usize = 3;
/// Modules that stay loaded because they hook the console at once.
const MAX_RESIDENT: usize = 8;
/// The hooks whose functions the editor calls through the module, as HIEW
/// calls its imports: screens pass through a hooked `WriteConsoleOutputW`,
/// keys through a hooked `ReadConsoleInputA`. HIEW calls neither
/// `ReadConsoleInputW` nor `WriteConsoleOutputA`.
const PASSED_HOOKS: u32 = wire::HOOK_WRITE_OUTPUT_W | wire::HOOK_READ_INPUT_A;

/// A module file in the folder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct HemFile {
    pub(super) path: PathBuf,
    pub(super) file: String,
    pub(super) availability: HemAvailability,
}

/// How F11 may offer one original module on this host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum HemAvailability {
    #[cfg(windows)]
    Native,
    #[cfg(not(windows))]
    Qualified(QualifiedModule),
    #[cfg(not(windows))]
    BestEffort,
    /// A module that was built from source for this system.
    Rebuilt,
    #[cfg_attr(windows, allow(dead_code))]
    Unavailable(String),
}

impl HemAvailability {
    pub(super) fn row_label(&self) -> &'static str {
        match self {
            #[cfg(windows)]
            Self::Native => "Native",
            #[cfg(not(windows))]
            Self::Qualified(_) => "Qualified",
            #[cfg(not(windows))]
            Self::BestEffort => "Best effort",
            Self::Rebuilt => "Rebuilt",
            Self::Unavailable(_) => "Unavailable",
        }
    }

    fn detail(&self) -> String {
        match self {
            #[cfg(windows)]
            Self::Native => "Native HEM module: it runs with your rights, outside any sandbox".into(),
            #[cfg(not(windows))]
            Self::Qualified(artifact) => format!(
                "Qualified portable HEM: exact {} artifact; recorded scenarios retain their evidence",
                artifact.name()
            ),
            #[cfg(not(windows))]
            Self::BestEffort => "Best effort portable HEM: no parity or support claim; the generic restricted policy applies".into(),
            Self::Rebuilt => "Built for this system: it runs with your rights, outside any sandbox".into(),
            Self::Unavailable(reason) => format!("Unavailable: {reason}"),
        }
    }
}

/// The module folder, what it holds, and the saved grants.
#[derive(Default)]
pub(super) struct HemModules {
    /// The folder to scan; `None` when the program location is unknown.
    pub(super) directory: Option<PathBuf>,
    scanned: bool,
    pub(super) files: Vec<HemFile>,
    /// Why the folder could not be read.
    pub(super) folder_problem: Option<String>,
    /// Why modules cannot run here, such as a missing helper.
    pub(super) unavailable: Option<String>,
    grants: Vec<HemGrant>,
    /// Where grants are saved; `None` keeps them for the session.
    pub(super) grants_path: Option<PathBuf>,
    /// One immutable portable-runtime policy resolved at editor startup.
    pub(super) policy: ResourcePolicy,
    /// Invalid portable-resource settings fall back to defaults; keep that
    /// fact visible in the HEM catalog after the startup notice disappears.
    pub(super) policy_warning: Option<String>,
    /// Set when a module ends on Windows. It shared the console and may have
    /// written to it, so the next frame repaints the whole screen. Elsewhere
    /// a module has no terminal, and the repaint would ask the terminal for
    /// its cursor and end the editor when no answer comes.
    pub(super) repaint: bool,
    /// Modules that hooked a console function of the helper's program and
    /// stay loaded, as every module stays loaded in HIEW.
    pub(super) resident: Vec<Resident>,
    /// Keys a portable module wrote to the guest console. Deliver them only
    /// after its dialogs have closed, in the order the module wrote them.
    console_input: VecDeque<KeyRecord>,
    /// Modules that F9 unloaded in F11. Enter does not run them until F10
    /// loads them again, as in HIEW.
    unloaded: Vec<PathBuf>,
    /// What this session learned about each module file, for F6 Info.
    facts: Vec<(PathBuf, ModuleFacts)>,
}

/// What the session learned about one module file. HIEW loads every module
/// at startup; hiewbie loads one when the user runs it or asks F6 Info for
/// it, and keeps what it learned here. Registration and execution are kept
/// apart: an Info load registers the module and never runs it.
#[derive(Clone, Debug, Default)]
pub(super) struct ModuleFacts {
    /// The SHA-256 of the file that registered. A changed file registers
    /// again before Info shows it.
    sha256: Option<String>,
    pub(super) registration: Option<wire::Module>,
    /// The module registered only a Hem2Hem gate: other modules call it,
    /// and it has no entry point to run on its own.
    pub(super) peer_only: bool,
    /// Why the last load failed, if it did. A module that registered only a
    /// Hem2Hem gate did not fail.
    pub(super) load_error: Option<String>,
    /// How the last run ended.
    pub(super) result: Option<String>,
    /// The SDK memory counters when the last run ended; `None` before a
    /// run, or when the last run ended without them.
    pub(super) memory: Option<MemoryStats>,
    /// `ImageBase` from the file's PE header, read without loading it.
    pub(super) preferred_base: Option<u32>,
    /// Data execution prevention as the helper reported it at the last
    /// load, whether the load succeeded or failed.
    pub(super) dep: Option<wire::Dep>,
    /// Why no registration was retrieved when Info last asked for one: the
    /// user declined or canceled the load, or the helper did not start.
    pub(super) withheld: Option<&'static str>,
}

/// `ImageBase` of a module file, from at most the first 64 KiB.
fn preferred_base(path: &Path) -> Option<u32> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(64 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    imports::header(&bytes).ok().map(|image| image.image_base)
}

/// A module that stays loaded after its run, because the editor calls a
/// console function through the hook it installed.
pub(super) struct Resident {
    path: PathBuf,
    name: String,
    session: Session,
    hooks: u32,
}

impl Drop for HemModules {
    /// Unloads the resident modules, as HIEW unloads its modules when it
    /// exits.
    fn drop(&mut self) {
        for mut resident in self.resident.drain(..) {
            let _ = resident.session.unload();
        }
    }
}

/// The `Hem` folder next to the program, as in HIEW.
pub(super) fn default_directory() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    Some(program.parent()?.join("Hem"))
}

/// Why this build cannot run original modules, or `None`.
fn unavailable_reason() -> Option<String> {
    hem_run::helper_path().err()
}

impl HemModules {
    /// A module's queued keys cannot answer a new recovery question.
    pub(super) fn clear_console_input(&mut self) {
        self.console_input.clear();
    }

    /// Reads the folder and the grants once, or again after a rescan.
    pub(super) fn scan(&mut self, again: bool) {
        if self.scanned && !again {
            return;
        }
        self.scanned = true;
        self.files.clear();
        self.folder_problem = None;
        self.unavailable = unavailable_reason();
        if let Some(path) = &self.grants_path {
            match hem_grants::read(path) {
                Ok(grants) => self.grants = grants,
                Err(error) => self.folder_problem = Some(error),
            }
        }
        let Some(directory) = &self.directory else {
            return;
        };
        match list_modules(directory, &self.policy) {
            Ok(files) => self.files = files,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                self.folder_problem = Some(format!("{}: {error}", directory.display()));
            }
        }
    }

    pub(super) fn len(&self) -> usize {
        self.files.len()
    }

    /// Whether a module can run on this host. F11 lists the others only
    /// with F5 Hidden.
    pub(super) fn offered(&self, index: usize) -> bool {
        self.files
            .get(index)
            .is_some_and(|file| self.problem(file).is_none())
    }

    /// Why a listed module cannot run. Only original modules need the helper.
    fn problem<'a>(&'a self, file: &'a HemFile) -> Option<&'a str> {
        match &file.availability {
            HemAvailability::Rebuilt => None,
            HemAvailability::Unavailable(reason) => {
                Some(self.unavailable.as_deref().unwrap_or(reason))
            }
            _ => self.unavailable.as_deref(),
        }
    }

    /// Whether a module is offered and not unloaded with F9: F11 shows its
    /// bullet.
    pub(super) fn loaded(&self, index: usize) -> bool {
        self.offered(index) && !self.unloaded.contains(&self.files[index].path)
    }

    /// F9 in F11: the module stops being offered until F10, and a module
    /// that stayed loaded for a hook ends now.
    pub(super) fn unload(&mut self, index: usize) -> Result<String, String> {
        if !self.loaded(index) {
            return Err("The selected module is not loaded".into());
        }
        let file = self.files[index].clone();
        if let Some(mut resident) = self.take_resident(&file.path) {
            let _ = resident.session.unload();
            self.repaint = cfg!(windows);
        }
        self.unloaded.push(file.path);
        Ok(format!("Unloaded {}; F10 loads it again", file.file))
    }

    /// F10 in F11: offer an unloaded module again.
    pub(super) fn load(&mut self, index: usize) -> Result<String, String> {
        let file = self
            .files
            .get(index)
            .ok_or("The module is no longer listed")?;
        if let Some(reason) = self.problem(file) {
            return Err(reason.to_owned());
        }
        if !self.unloaded.contains(&file.path) {
            return Err("The selected module is loaded".into());
        }
        let message = format!("Loaded {}", file.file);
        let path = file.path.clone();
        self.unloaded.retain(|unloaded| *unloaded != path);
        Ok(message)
    }

    /// Whether a module stayed loaded after its run for a hook.
    pub(super) fn is_resident(&self, path: &Path) -> bool {
        self.resident.iter().any(|resident| resident.path == path)
    }

    /// What the session learned about a module file.
    pub(super) fn facts(&self, path: &Path) -> Option<&ModuleFacts> {
        self.facts
            .iter()
            .find_map(|(known, facts)| (known == path).then_some(facts))
    }

    pub(super) fn facts_mut(&mut self, path: &Path) -> &mut ModuleFacts {
        let index = match self.facts.iter().position(|(known, _)| known == path) {
            Some(index) => index,
            None => {
                self.facts
                    .push((path.to_path_buf(), ModuleFacts::default()));
                self.facts.len() - 1
            }
        };
        &mut self.facts[index].1
    }

    /// How the last run of a module ended.
    pub(super) fn result(&self, path: &Path) -> Option<&str> {
        self.facts(path)?.result.as_deref()
    }

    pub(super) fn record_result(&mut self, path: &Path, result: String) {
        self.facts_mut(path).result = Some(result);
    }

    pub(super) fn record_memory(&mut self, path: &Path, memory: Option<MemoryStats>) {
        self.facts_mut(path).memory = memory;
    }

    /// Keeps data execution prevention as the helper reported it.
    fn record_dep(&mut self, path: &Path, dep: wire::Dep) {
        self.facts_mut(path).dep = Some(dep);
    }

    /// Says why Info shows no registration: `reason` completes "not
    /// retrieved: ".
    fn record_withheld(&mut self, path: &Path, reason: &'static str) {
        self.facts_mut(path).withheld = Some(reason);
    }

    /// The registration of a module that loaded in this session.
    pub(super) fn registration(&self, path: &Path) -> Option<&wire::Module> {
        self.facts(path)?.registration.as_ref()
    }

    /// Whether the registration came from the file as it is now.
    fn registered(&self, path: &Path, sha256: &str) -> bool {
        self.facts(path).is_some_and(|facts| {
            facts.registration.is_some() && facts.sha256.as_deref() == Some(sha256)
        })
    }

    /// Keeps a module's registration from a load of the file with `sha256`.
    pub(super) fn record_registration(
        &mut self,
        path: &Path,
        module: wire::Module,
        sha256: Option<String>,
        peer_only: bool,
    ) {
        let facts = self.facts_mut(path);
        facts.registration = Some(module);
        facts.sha256 = sha256;
        facts.peer_only = peer_only;
        facts.load_error = None;
        facts.withheld = None;
    }

    /// Why the last load of a module failed, if it did.
    pub(super) fn load_error(&self, path: &Path) -> Option<&str> {
        self.facts(path)?.load_error.as_deref()
    }

    pub(super) fn record_load_error(&mut self, path: &Path, error: String) {
        let facts = self.facts_mut(path);
        facts.registration = None;
        facts.sha256 = None;
        facts.peer_only = false;
        facts.load_error = Some(error);
        facts.withheld = None;
    }

    /// Takes the resident module of a file, to run it again in its helper.
    fn take_resident(&mut self, path: &Path) -> Option<Resident> {
        let index = self
            .resident
            .iter()
            .position(|resident| resident.path == path)?;
        Some(self.resident.remove(index))
    }

    /// Whether a resident module changes the editor's screens.
    pub(super) fn passes_screens(&self) -> bool {
        self.resident
            .iter()
            .any(|resident| resident.hooks & wire::HOOK_WRITE_OUTPUT_W != 0)
    }

    /// Whether a resident module translates the editor's keys.
    #[cfg(windows)]
    pub(super) fn passes_keys(&self) -> bool {
        self.resident
            .iter()
            .any(|resident| resident.hooks & wire::HOOK_READ_INPUT_A != 0)
    }

    /// Passes a key through each resident module that hooked
    /// `ReadConsoleInputA`, in the order they were loaded, as HIEW reads each
    /// key. Returns the key the last one left, or none when one swallowed
    /// it. A module that fails is ended and the key goes on unchanged; the
    /// returned text says so.
    #[cfg(windows)]
    pub(super) fn pass_key(
        &mut self,
        mut key: wire::KeyRecord,
    ) -> (Option<wire::KeyRecord>, Option<String>) {
        let mut failed = None;
        let mut index = 0;
        while index < self.resident.len() {
            let resident = &mut self.resident[index];
            if resident.hooks & wire::HOOK_READ_INPUT_A == 0 {
                index += 1;
                continue;
            }
            match resident.session.key(key) {
                Ok((Some(passed), _)) => {
                    key = passed;
                    index += 1;
                }
                Ok((None, _)) => return (None, failed),
                Err(reason) => {
                    let mut resident = self.resident.remove(index);
                    resident.session.stop();
                    failed = Some(format!(
                        "{}: unloaded, it could not read the key: {}",
                        resident.name,
                        escaped_text(&reason)
                    ));
                }
            }
        }
        (Some(key), failed)
    }

    /// Writes a screen through each resident module that hooked
    /// `WriteConsoleOutputW`, in the order they were loaded, each getting the
    /// cells the previous one left. A module that fails is ended; the
    /// returned text says so.
    pub(super) fn pass_screen(
        &mut self,
        columns: u16,
        rows: u16,
        mut cells: Vec<u32>,
    ) -> Option<String> {
        let mut failed = None;
        let mut index = 0;
        while index < self.resident.len() {
            let resident = &mut self.resident[index];
            if resident.hooks & wire::HOOK_WRITE_OUTPUT_W == 0 {
                index += 1;
                continue;
            }
            match resident.session.screen(columns, rows, false, cells.clone()) {
                Ok(changed) => {
                    cells = changed;
                    index += 1;
                }
                Err(reason) => {
                    let mut resident = self.resident.remove(index);
                    resident.session.stop();
                    failed = Some(format!(
                        "{}: unloaded, its console output failed: {}",
                        resident.name,
                        escaped_text(&reason)
                    ));
                }
            }
        }
        failed
    }

    fn granted(&self, sha256: &str) -> bool {
        self.grants.iter().any(|grant| grant.sha256 == sha256)
    }

    /// Saves a grant for the hash; without a place to save it, it lasts for
    /// the session.
    fn grant(&mut self, sha256: &str, file: &str) -> Result<(), String> {
        if self.granted(sha256) {
            return Ok(());
        }
        let mut grants = self.grants.clone();
        if grants.len() >= MAX_GRANTS {
            return Err(format!(
                "At most {MAX_GRANTS} HEM modules can be always allowed"
            ));
        }
        grants.push(HemGrant {
            sha256: sha256.to_owned(),
            file: file.to_owned(),
        });
        if let Some(path) = &self.grants_path {
            hem_grants::write(path, grants.clone())?;
        }
        self.grants = grants;
        Ok(())
    }

    /// The catalog footer line about original modules.
    pub(super) fn status(&self) -> String {
        if let Some(problem) = &self.folder_problem {
            return escaped_text(problem);
        }
        if let Some(warning) = &self.policy_warning {
            return escaped_text(warning);
        }
        match (&self.unavailable, self.files.len(), &self.directory) {
            (Some(_), _, _) => "HEM helper is not installed".into(),
            (None, 0, Some(directory)) => format!(
                "No HEM modules in {}",
                escaped_text(&directory.display().to_string())
            ),
            (None, 0, None) => "No folder for HEM modules".into(),
            (None, count, _) => {
                #[cfg(windows)]
                {
                    format!("{count} HEM modules run through the 32-bit helper")
                }
                #[cfg(not(windows))]
                {
                    let qualified = self
                        .files
                        .iter()
                        .filter(|file| matches!(&file.availability, HemAvailability::Qualified(_)))
                        .count();
                    let best_effort = self
                        .files
                        .iter()
                        .filter(|file| matches!(&file.availability, HemAvailability::BestEffort))
                        .count();
                    format!(
                        "{qualified} qualified · {best_effort} best effort of {count} HEM modules"
                    )
                }
            }
        }
    }

    /// The row of F6 Info that says why no original module runs, or `None`.
    /// The footer that sends the user there does not depend on the selection,
    /// so the box of any entry has it.
    pub(super) fn helper_problem(&self) -> Option<String> {
        self.unavailable
            .as_ref()
            .map(|reason| format!("{reason}. The .hxe extensions work without it."))
    }

    /// The detail line of a module row.
    pub(super) fn detail(&self, index: usize) -> Option<String> {
        let file = self.files.get(index)?;
        if file.availability == HemAvailability::Rebuilt {
            return Some(file.availability.detail());
        }
        Some(match &self.unavailable {
            Some(reason) => format!("{}: {reason}", file.file),
            None => {
                #[cfg(windows)]
                {
                    file.availability.detail()
                }
                #[cfg(not(windows))]
                {
                    match &file.availability {
                        HemAvailability::Unavailable(_) => file.availability.detail(),
                        _ => format!(
                            "HEM {}/file · {}/total · {} mods · {}/guest · {}",
                            budget(self.policy.module_bytes),
                            budget(self.policy.total_module_bytes),
                            self.policy.module_count,
                            budget(self.policy.memory_bytes),
                            file.availability.detail()
                        ),
                    }
                }
            }
        })
    }
}

fn list_modules(directory: &Path, policy: &ResourcePolicy) -> std::io::Result<Vec<HemFile>> {
    let mut files = Vec::new();
    #[cfg(not(windows))]
    let mut preflight_bytes = MAX_CATALOG_BYTES;
    for (index, entry) in fs::read_dir(directory)?.enumerate() {
        if index >= MAX_FOLDER_ENTRIES {
            return Err(std::io::Error::other(format!(
                "more than {MAX_FOLDER_ENTRIES} entries"
            )));
        }
        let entry = entry?;
        let path = entry.path();
        let is_module = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("hem"));
        if !entry.file_type()?.is_file() {
            continue;
        }
        let file = entry.file_name().to_string_lossy().into_owned();
        // The folder can have libraries that modules need; only a library
        // with the export of a module is one.
        if crate::native_plugin::is_library(&path) {
            if let Some(availability) = inspect_library(&path) {
                files.push(HemFile {
                    path,
                    file,
                    availability,
                });
            }
            continue;
        }
        if is_module {
            #[cfg(windows)]
            let availability = inspect_module(&path, &file, policy);
            #[cfg(not(windows))]
            let availability = inspect_module(&path, &file, policy, &mut preflight_bytes);
            files.push(HemFile {
                file,
                path,
                availability,
            });
        }
    }
    files.sort_by_key(|module| module.file.to_lowercase());
    Ok(files)
}

/// Whether a library of the folder is a module that was built for this system.
/// Nothing runs: the file is only searched for the name of the export.
fn inspect_library(path: &Path) -> Option<HemAvailability> {
    let length = fs::metadata(path).ok()?.len();
    if length > portable::MAX_MODULE_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    crate::native_plugin::is_rebuilt_hem(&bytes).then_some(HemAvailability::Rebuilt)
}

/// Reads and validates one PE32 x86 HEM file under its effective resource
/// policy. The returned status describes evidence only; it never widens the
/// runtime's generic restricted authority.
fn read_module(
    path: &Path,
    file: &str,
    policy: &ResourcePolicy,
    primary: bool,
) -> Result<(String, bool, EffectivePolicy, HemAvailability), String> {
    let opened = fs::File::open(path).map_err(|error| format!("{file}: {error}"))?;
    let mut bytes = Vec::new();
    opened
        .take(portable::MAX_MODULE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{file}: {error}"))?;
    if bytes.len() as u64 > portable::MAX_MODULE_BYTES {
        return Err(format!(
            "{file}: larger than the supported {} MiB implementation limit",
            portable::MAX_MODULE_BYTES >> 20
        ));
    }
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    let effective = policy.effective(&digest, primary);
    if bytes.len() as u64 > effective.module_bytes {
        return Err(format!(
            "{file}: {} bytes, effective per-module limit is {} bytes; increase hem.portable.module_bytes or its artifact override",
            bytes.len(),
            effective.module_bytes
        ));
    }
    if crate::native_plugin::is_rebuilt_hem(&bytes) {
        if !primary {
            return Err(format!(
                "{file}: a module built for this system serves no other module"
            ));
        }
        return Ok((
            hex_digest(&digest),
            true,
            effective,
            HemAvailability::Rebuilt,
        ));
    }
    let image = imports::read(&bytes).map_err(|error| format!("{file}: {error}"))?;
    if image.machine != MACHINE_I386 || !image.is_dll() {
        return Err(format!(
            "{file}: not a 32-bit x86 DLL, which the helper needs"
        ));
    }
    #[cfg(windows)]
    let availability = HemAvailability::Native;
    #[cfg(not(windows))]
    let availability = match Qualification::from_digest(&digest) {
        Qualification::Qualified(artifact) => HemAvailability::Qualified(artifact),
        Qualification::BestEffort => HemAvailability::BestEffort,
    };
    Ok((
        hex_digest(&digest),
        image.is_nx_compatible(),
        effective,
        availability,
    ))
}

#[cfg(windows)]
fn inspect_module(_path: &Path, _file: &str, _policy: &ResourcePolicy) -> HemAvailability {
    HemAvailability::Native
}

#[cfg(not(windows))]
fn inspect_module(
    path: &Path,
    file: &str,
    policy: &ResourcePolicy,
    remaining: &mut u64,
) -> HemAvailability {
    let length = match fs::metadata(path) {
        Ok(metadata) => metadata.len(),
        Err(error) => return HemAvailability::Unavailable(format!("{file}: {error}")),
    };
    if length > portable::MAX_MODULE_BYTES {
        return HemAvailability::Unavailable(format!(
            "{file}: larger than the supported {} MiB implementation limit",
            portable::MAX_MODULE_BYTES >> 20
        ));
    }
    if length > *remaining {
        // A catalog entry cannot claim availability without checking its
        // bytes and PE header.
        return HemAvailability::Unavailable(
            "F11 scan budget exhausted before verification; remove modules and rescan".into(),
        );
    }
    *remaining -= length;
    read_module(path, file, policy, true)
        .map(|(_, _, _, availability)| availability)
        .unwrap_or_else(HemAvailability::Unavailable)
}

fn hex_digest(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(not(windows))]
fn budget(bytes: u64) -> String {
    if bytes.is_multiple_of(1 << 20) {
        format!("{}MiB", bytes >> 20)
    } else {
        format!("{bytes}B")
    }
}

/// Why a module loads: to run it, or only to read its registration for F6
/// Info. Both need the same grant, and both load through the same helper.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Purpose {
    Run,
    Info,
}

/// What the F11 dialog shows for an original module.
pub(super) enum HemDialog {
    /// The first load of a file: the user grants it or not.
    Consent {
        file: HemFile,
        purpose: Purpose,
        sha256: String,
        /// Portable-emulator limits selected by this exact artifact. Native
        /// Windows runs retain this value only for a common dialog shape.
        resources: EffectivePolicy,
        /// The module lacks the DEP-compatible mark, so the helper turns
        /// data execution prevention off for it.
        without_dep: bool,
    },
    /// Granted; the main loop starts the helper.
    Starting {
        file: HemFile,
        purpose: Purpose,
        /// The SHA-256 the grant named, kept with the registration.
        sha256: String,
        started: Instant,
        shown: u64,
        stage: String,
        loading: Option<Box<LoadingSession>>,
        stamp: Option<FileStamp>,
    },
    Running(Box<HemRun>),
    Review(Box<HemReview>),
}

impl HemDialog {
    fn starting(file: HemFile, purpose: Purpose, sha256: String) -> Self {
        Self::Starting {
            file,
            purpose,
            sha256,
            started: Instant::now(),
            shown: 0,
            stage: "Starting the isolated helper".into(),
            loading: None,
            stamp: None,
        }
    }
}

/// One running module.
pub(super) struct HemRun {
    name: String,
    /// The module's file, which never loads again as its own peer.
    module: PathBuf,
    session: Session,
    gateway: Gateway,
    revision: Option<DocumentRevision>,
    /// The open file and its stamp from before the module loaded.
    path: PathBuf,
    stamp: Option<FileStamp>,
    asking: Option<Asking>,
    /// The user's answer, sent with the next step: after the module has the
    /// console again, so that it cannot draw before its screen is back.
    answer: Option<Reply>,
    /// What the module shows while it works, from MessageWaitOpen.
    waiting: Option<String>,
    /// Esc was pressed; the next IsKeyBreak reports it.
    break_requested: bool,
    /// An Escape key waits in the console the module was lent.
    escape_waiting: bool,
    /// IsKeyBreak reported that key; the editor consumes it.
    escape_taken: bool,
    started: Instant,
    /// The whole seconds of the run that the dialog shows.
    shown: u64,
    /// The console hooks of the module: those it had as a resident before
    /// this run, and those the helper reported during it.
    hooks: u32,
    /// Hooks the editor stopped passing through after they failed.
    failed_hooks: u32,
    /// Highest-fidelity text the emulated module published on its guest
    /// clipboard during this invocation.
    clipboard: Option<(u8, String)>,
    console_input: Vec<KeyRecord>,
}

/// A question of the module that waits for the user.
enum Asking {
    Message {
        title: String,
        text: String,
    },
    Window {
        title: String,
        lines: Vec<String>,
        width: i32,
        keys: Box<Keys>,
        scroll: ListScroll,
    },
    Menu {
        title: String,
        lines: Vec<String>,
        width: i32,
        keys: Box<Keys>,
        selected: usize,
    },
    Text {
        title: String,
        initial: String,
        capacity: u32,
        field: TextField,
    },
    Dual {
        title: String,
        initial: Vec<u8>,
        capacity: u32,
        hex: bool,
        field: TextField,
    },
    /// The module asked for the Hem2Hem gate of a module in the folder that
    /// has no grant: load it as a peer?
    Peer {
        short_name: String,
        file: HemFile,
        sha256: String,
    },
}

/// The reply that loads `file` as a peer.
fn load_peer(file: &HemFile) -> Reply {
    Reply::Text {
        status: status::OK,
        text: file.path.to_string_lossy().into_owned(),
    }
}

/// The reply for a peer that is not loaded.
fn no_peer() -> Reply {
    Reply::Text {
        status: status::MODULE_NOT_FOUND,
        text: String::new(),
    }
}

/// What a finished module proposes, and what happened.
pub(super) struct HemReview {
    name: String,
    owner: String,
    revision: Option<DocumentRevision>,
    outcome: String,
    proposal: Option<ProposedEdit>,
    labels: Vec<Label>,
    colors: Vec<Colored>,
    notes: Vec<String>,
    /// The names, comments and colors show in the views.
    marked: bool,
    /// They are the module's own annotations, until F4 removes them.
    kept: bool,
    error: Option<String>,
    /// The module changed the file or asked to read it again: closing the
    /// review reads it again, as Alt+F4 does.
    reread: bool,
}

/// The code a module receives for a function key with modifiers.
fn key_code(key: KeyEvent) -> Option<u32> {
    let KeyCode::F(number) = key.code else {
        return None;
    };
    let modifiers = if key.modifiers.contains(KeyModifiers::ALT) {
        Modifiers::Alt
    } else if key.modifiers.contains(KeyModifiers::CONTROL) {
        Modifiers::Control
    } else if key.modifiers.contains(KeyModifiers::SHIFT) {
        Modifiers::Shift
    } else {
        Modifiers::None
    };
    abi::function_key(modifiers, number)
}

fn parse_hex(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

impl Asking {
    fn new(request: Request) -> Result<Self, Request> {
        Ok(match request {
            Request::Message { title, text } => Self::Message { title, text },
            Request::Window {
                title,
                lines,
                width,
                keys,
            } => Self::Window {
                title,
                lines,
                width,
                keys,
                scroll: ListScroll::default(),
            },
            Request::Menu {
                title,
                lines,
                width,
                start,
                keys,
                ..
            } => {
                let last = lines.len().saturating_sub(1);
                let selected = usize::try_from(start.saturating_sub(1))
                    .unwrap_or(0)
                    .min(last);
                Self::Menu {
                    title,
                    lines,
                    width,
                    keys,
                    selected,
                }
            }
            Request::GetString {
                title,
                initial,
                capacity,
            } => Self::Text {
                field: TextField::extension_argument(&initial),
                title,
                initial,
                capacity,
            },
            Request::GetFilename { title, initial } => Self::Text {
                field: TextField::extension_argument(&initial),
                title,
                initial,
                capacity: 260,
            },
            Request::GetStringDual {
                title,
                initial,
                capacity,
                hex,
            } => {
                let shown = if hex {
                    initial.iter().map(|byte| format!("{byte:02X}")).collect()
                } else {
                    String::from_utf8_lossy(&initial).into_owned()
                };
                Self::Dual {
                    field: TextField::extension_argument(&shown),
                    title,
                    initial,
                    capacity,
                    hex,
                }
            }
            other => return Err(other),
        })
    }

    /// The reply for a key, `Ok(None)` when the dialog stays, or a problem
    /// to show.
    fn key(&mut self, key: KeyEvent) -> Result<Option<Reply>, &'static str> {
        let escape = key.code == KeyCode::Esc;
        match self {
            Self::Message { .. } => Ok(match key.code {
                KeyCode::Enter => Some(Reply::Status(0x0D)),
                KeyCode::Esc => Some(Reply::Status(0x1B)),
                KeyCode::Char(character) if character.is_ascii_alphanumeric() => Some(
                    Reply::Status(i32::from(character.to_ascii_uppercase() as u8)),
                ),
                _ => None,
            }),
            Self::Window {
                lines,
                keys,
                scroll,
                ..
            } => Ok(match key_code(key) {
                Some(code) if pressable(keys, code) => Some(Reply::Choice {
                    status: status::OK,
                    key: code,
                }),
                _ if escape || key.code == KeyCode::Enter => Some(Reply::Choice {
                    status: status::OK,
                    key: 0,
                }),
                _ => {
                    if key.modifiers.is_empty() {
                        scroll.key(key.code, lines.len());
                    }
                    None
                }
            }),
            Self::Menu {
                lines,
                keys,
                selected,
                ..
            } => {
                let last = lines.len().saturating_sub(1);
                let item = i32::try_from(*selected + 1).unwrap_or(i32::MAX);
                Ok(match (key.code, key_code(key)) {
                    (_, Some(code)) if pressable(keys, code) => Some(Reply::Choice {
                        status: item,
                        key: code,
                    }),
                    (KeyCode::Enter, _) if !lines.is_empty() => Some(Reply::Choice {
                        status: item,
                        key: 0,
                    }),
                    (KeyCode::Esc, _) => Some(Reply::Choice {
                        status: status::INPUT_ESC,
                        key: 0,
                    }),
                    (KeyCode::Up, _) => {
                        *selected = selected.saturating_sub(1);
                        None
                    }
                    (KeyCode::Down, _) => {
                        *selected = (*selected + 1).min(last);
                        None
                    }
                    (KeyCode::PageUp, _) => {
                        *selected = selected.saturating_sub(MENU_LINES);
                        None
                    }
                    (KeyCode::PageDown, _) => {
                        *selected = (*selected + MENU_LINES).min(last);
                        None
                    }
                    (KeyCode::Home, _) => {
                        *selected = 0;
                        None
                    }
                    (KeyCode::End, _) => {
                        *selected = last;
                        None
                    }
                    _ => None,
                })
            }
            Self::Text {
                initial,
                capacity,
                field,
                ..
            } => match key.code {
                KeyCode::Enter => {
                    let limit = usize::try_from(capacity.saturating_sub(1)).unwrap_or(0);
                    let text = field.text();
                    if text.len() > limit {
                        return Err("The module takes fewer characters");
                    }
                    Ok(Some(Reply::Text {
                        status: status::INPUT_ENTER,
                        text,
                    }))
                }
                KeyCode::Esc => Ok(Some(Reply::Text {
                    status: status::INPUT_ESC,
                    text: initial.clone(),
                })),
                _ => field.edit(key).map(|_| None),
            },
            Self::Dual {
                initial,
                capacity,
                hex,
                field,
                ..
            } => match key.code {
                KeyCode::Tab => {
                    *hex = !*hex;
                    Ok(None)
                }
                KeyCode::Enter => {
                    let text = field.text();
                    let mut bytes = if *hex {
                        parse_hex(&text).ok_or("Enter pairs of hexadecimal digits")?
                    } else {
                        text.into_bytes()
                    };
                    if bytes.is_empty() {
                        return Err("Enter at least one byte");
                    }
                    bytes.truncate(usize::try_from(*capacity).unwrap_or(0));
                    Ok(Some(Reply::Dual {
                        status: i32::try_from(bytes.len()).unwrap_or(i32::MAX),
                        bytes,
                        hex: *hex,
                    }))
                }
                KeyCode::Esc => Ok(Some(Reply::Dual {
                    status: status::INPUT_ESC,
                    bytes: initial.clone(),
                    hex: *hex,
                })),
                _ => field.edit(key).map(|_| None),
            },
            // Alt+F5 also saves a grant; the dialog's owner handles it.
            Self::Peer { file, .. } => Ok(match key.code {
                KeyCode::F(5) => Some(load_peer(file)),
                KeyCode::F(8) | KeyCode::Esc => Some(no_peer()),
                _ => None,
            }),
        }
    }
}

impl HemRun {
    /// Whether the module waits for the editor's answer and replaced the
    /// console function of `hook`. HIEW draws a module's dialogs and reads
    /// their keys inside the module's call, through such a function; the
    /// helper serves them while it waits. A module that works could not
    /// answer, so nothing passes through it then.
    fn waits_with(&self, hook: u32) -> bool {
        self.asking.is_some() && self.hooks & !self.failed_hooks & hook != 0
    }

    /// The module works and asks nothing, and no Escape waits for a stop.
    fn lends_console(&self) -> bool {
        self.asking.is_none() && !self.break_requested
    }

    /// Starts a run in a ready helper. A resident module stays loaded as in
    /// HIEW; a newly loaded module owns a fresh helper. A failure gives a
    /// resident module back.
    fn start_loaded<S: ByteSource>(
        file: &HemFile,
        editor: &mut hiewbie_core::Editor<S>,
        document: &str,
        path: &Path,
        mut session: Session,
        hooks: u32,
        stamp: Option<FileStamp>,
    ) -> Result<Self, (String, Option<Box<Resident>>)> {
        editor.refresh_analysis();
        let flags = hem_run::state_flags(editor);
        let name = session.module.name.clone();
        if let Some(reason) = hem_run::inactive_reason(session.module.flags, flags) {
            // F11 already prefixes the diagnostic with the module file.
            // A second name can push the required action off the row.
            if hooks != 0 {
                let resident = Resident {
                    path: file.path.clone(),
                    name,
                    session,
                    hooks,
                };
                return Err((reason, Some(Box::new(resident))));
            }
            let _ = session.unload();
            return Err((reason, None));
        }
        let revision = editor.document().revision().ok();
        let mut gateway = Gateway::new(editor, document);
        match session.grant_document(editor, document) {
            Ok(Some(note)) => gateway.notes.push(note),
            Ok(None) => {}
            Err(error) => return Err((error, None)),
        }
        for note in std::mem::take(&mut session.load_notes) {
            gateway.notes.push(note);
        }
        session
            .invoke(Invocation {
                flags,
                columns: 80,
                rows: 25,
                file_hash: hem_run::path_hash(document),
            })
            .map_err(|error| (format!("cannot reach the helper: {error}"), None))?;
        Ok(Self {
            name,
            module: file.path.clone(),
            session,
            gateway,
            revision,
            path: path.to_owned(),
            stamp,
            asking: None,
            answer: None,
            waiting: None,
            break_requested: false,
            escape_waiting: false,
            escape_taken: false,
            started: Instant::now(),
            shown: 0,
            hooks,
            failed_hooks: 0,
            clipboard: None,
            console_input: Vec::new(),
        })
    }
}

/// How a step of a run ended.
enum Stepped {
    Working,
    Asking,
    /// The module asked for a module that is not loaded, by short name.
    Peer(String),
    Returned(Returned),
    Failed(String),
}

impl<S: ByteSource> Ui<S> {
    /// The run that waits for the editor's answer with the hook `hook`.
    fn waiting_run(&mut self, hook: u32) -> Option<&mut HemRun> {
        match self.hem_dialog() {
            Some(HemDialog::Running(run)) if run.waits_with(hook) => Some(run.as_mut()),
            _ => None,
        }
    }

    fn has_waiting_run(&self, hook: u32) -> bool {
        match &self.dialog {
            Some(super::Dialog::Extensions(picker)) => {
                matches!(picker.hem.as_deref(), Some(HemDialog::Running(run)) if run.waits_with(hook))
            }
            _ => false,
        }
    }

    /// Whether the editor's screens pass through a module's
    /// `WriteConsoleOutputW`: a resident one, or one whose dialog is open.
    pub(super) fn passes_screens(&self) -> bool {
        self.hem.passes_screens() || self.has_waiting_run(wire::HOOK_WRITE_OUTPUT_W)
    }

    /// Writes a screen through the module whose dialog is open, then through
    /// the resident modules. A failure is reported; a resident module that
    /// fails is ended, and a running one ends with its run.
    pub(super) fn pass_screen(
        &mut self,
        columns: u16,
        rows: u16,
        mut cells: Vec<u32>,
    ) -> Option<String> {
        let mut failed = None;
        if let Some(run) = self.waiting_run(wire::HOOK_WRITE_OUTPUT_W) {
            match run.session.screen(columns, rows, false, cells.clone()) {
                Ok(changed) => cells = changed,
                Err(reason) => {
                    run.failed_hooks |= wire::HOOK_WRITE_OUTPUT_W;
                    failed = Some(format!(
                        "{}: its console output failed: {}",
                        run.name,
                        escaped_text(&reason)
                    ));
                }
            }
        }
        self.hem.pass_screen(columns, rows, cells).or(failed)
    }

    /// Whether the editor's keys pass through a module's
    /// `ReadConsoleInputA`: a resident one, or one whose dialog is open.
    #[cfg(windows)]
    pub(super) fn passes_keys(&self) -> bool {
        // A recovery decision needs a fresh key from the user. Passing
        // raw records to a module would also bypass the typeahead filter.
        if matches!(
            self.save_display,
            Some(super::SaveDisplay::Unfinished(_) | super::SaveDisplay::Damage(_))
        ) {
            return false;
        }
        self.hem.passes_keys() || self.has_waiting_run(wire::HOOK_READ_INPUT_A)
    }

    /// Passes a key through the module whose dialog is open, then through
    /// the resident modules. Returns the key they left, or none when one
    /// swallowed it, and a failure to report.
    #[cfg(windows)]
    pub(super) fn pass_key(
        &mut self,
        mut key: wire::KeyRecord,
    ) -> (Option<wire::KeyRecord>, Option<String>) {
        let mut failed = None;
        if let Some(run) = self.waiting_run(wire::HOOK_READ_INPUT_A) {
            match run.session.key(key) {
                Ok((Some(passed), _)) => key = passed,
                Ok((None, _)) => return (None, None),
                Err(reason) => {
                    run.failed_hooks |= wire::HOOK_READ_INPUT_A;
                    failed = Some(format!(
                        "{}: it could not read the key: {}",
                        run.name,
                        escaped_text(&reason)
                    ));
                }
            }
        }
        let (passed, resident_failed) = self.hem.pass_key(key);
        (passed, resident_failed.or(failed))
    }

    /// The dialog of a module that runs or waits, if any.
    fn hem_dialog(&mut self) -> Option<&mut HemDialog> {
        match &mut self.dialog {
            Some(super::Dialog::Extensions(picker)) => picker.hem.as_deref_mut(),
            _ => None,
        }
    }

    /// Enter on a module row: ask for the grant or start it.
    pub(super) fn select_hem(&mut self, index: usize) -> Result<HemDialog, String> {
        self.prepare_hem(index, Purpose::Run)
    }

    /// F6 on a module row. Info shows at once what the session knows when
    /// the file registered in it as it is now, or when it cannot load here.
    /// Otherwise the module loads for its registration, after the same grant
    /// as a run, and nothing calls its entry point.
    pub(super) fn info_hem(&mut self, index: usize) -> Result<Option<HemDialog>, String> {
        let Some(file) = self.hem.files.get(index) else {
            return Ok(None);
        };
        if self.hem.problem(file).is_some() {
            let (path, base) = (file.path.clone(), preferred_base(&file.path));
            self.hem.facts_mut(&path).preferred_base = base;
            return Ok(None);
        }
        let (path, name) = (file.path.clone(), file.file.clone());
        let base = preferred_base(&path);
        self.hem.facts_mut(&path).preferred_base = base;
        let (sha256, ..) = read_module(&path, &name, &self.hem.policy, true)?;
        if self.hem.registered(&path, &sha256) || self.hem.is_resident(&path) {
            return Ok(None);
        }
        self.prepare_hem(index, Purpose::Info).map(Some)
    }

    fn prepare_hem(&mut self, index: usize, purpose: Purpose) -> Result<HemDialog, String> {
        let mut file = self
            .hem
            .files
            .get(index)
            .cloned()
            .ok_or("The module is no longer listed")?;
        if let Some(reason) = self.hem.problem(&file) {
            return Err(reason.to_owned());
        }
        let (sha256, nx_compatible, resources, availability) =
            read_module(&file.path, &file.file, &self.hem.policy, true)?;
        file.availability = availability;
        Ok(if self.hem.granted(&sha256) {
            HemDialog::starting(file, purpose, sha256)
        } else {
            HemDialog::Consent {
                file,
                purpose,
                sha256,
                resources,
                without_dep: !nx_compatible,
            }
        })
    }

    /// Whether the main loop should call [`Self::step_hem`] without waiting
    /// for input.
    /// Whether a module runs and asks nothing, so that the console is its
    /// own, as in HIEW: the editor neither draws nor reads keys until the
    /// module asks something, ends, or leaves an Escape unread.
    /// The console is lent before the module loads, so that the module never
    /// draws before the editor has stopped drawing.
    #[cfg(windows)]
    pub(super) fn hem_lends_console(&mut self) -> bool {
        match self.hem_dialog() {
            Some(HemDialog::Starting { .. }) => true,
            Some(HemDialog::Running(run)) => run.lends_console(),
            _ => false,
        }
    }

    /// Whether a module loads or runs, asking or not.
    #[cfg(windows)]
    pub(super) fn hem_running(&mut self) -> bool {
        matches!(
            self.hem_dialog(),
            Some(HemDialog::Starting { .. } | HemDialog::Running(_))
        )
    }

    /// What the running module shows while it works.
    #[cfg(windows)]
    pub(super) fn hem_waiting(&mut self) -> Option<String> {
        match self.hem_dialog() {
            Some(HemDialog::Running(run)) => run.waiting.clone(),
            _ => None,
        }
    }

    /// Tells the run whether an Escape key waits in the lent console.
    #[cfg(windows)]
    pub(super) fn set_hem_escape_waiting(&mut self, waiting: bool) {
        if let Some(HemDialog::Running(run)) = self.hem_dialog() {
            run.escape_waiting = waiting;
        }
    }

    /// Whether IsKeyBreak reported the waiting Escape key, which the editor
    /// then consumes.
    #[cfg(windows)]
    pub(super) fn take_hem_escape(&mut self) -> bool {
        match self.hem_dialog() {
            Some(HemDialog::Running(run)) => std::mem::take(&mut run.escape_taken),
            _ => false,
        }
    }

    /// Return a key written by a portable module once every HEM dialog has
    /// closed. Keys are never replayed into the catalog or review itself.
    pub(super) fn take_hem_console_key(&mut self) -> Option<KeyRecord> {
        self.dialog
            .is_none()
            .then(|| self.hem.console_input.pop_front())
            .flatten()
    }

    pub(super) fn hem_pending(&mut self) -> bool {
        match self.hem_dialog() {
            Some(HemDialog::Starting { .. }) => true,
            Some(HemDialog::Running(run)) => run.asking.is_none(),
            _ => false,
        }
    }

    /// Starts a granted module or serves its gateway calls for a moment.
    /// Returns whether the screen changed.
    pub(super) fn step_hem(&mut self) -> bool {
        let document = self.label.clone();
        let path = self.source_path.clone();
        let policy = self.hem.policy.clone();
        let Some(super::Dialog::Extensions(picker)) = &mut self.dialog else {
            return false;
        };
        let Some(dialog) = picker.hem.as_deref_mut() else {
            return false;
        };
        // An Info load ends with the Info box, once the picker is free.
        let mut info: Option<(PathBuf, Option<String>)> = None;
        let changed = match dialog {
            HemDialog::Starting {
                file,
                purpose,
                sha256,
                started,
                shown,
                stage,
                loading,
                stamp,
            } => 'starting: {
                let file = file.clone();
                let purpose = *purpose;
                if loading.is_none() {
                    // Taken before the module loads, since its load code runs too.
                    *stamp = FileStamp::read(&path);
                    if purpose == Purpose::Run
                        && let Some(resident) = self.hem.take_resident(&file.path)
                    {
                        match HemRun::start_loaded(
                            &file,
                            &mut self.editor,
                            &document,
                            &path,
                            resident.session,
                            resident.hooks,
                            stamp.take(),
                        ) {
                            Ok(run) => {
                                picker.hem = Some(Box::new(HemDialog::Running(Box::new(run))))
                            }
                            Err((error, resident)) => {
                                self.hem.resident.extend(resident.map(|resident| *resident));
                                picker.hem = None;
                                picker.error = Some(format!(
                                    "{}: {}; the document is unchanged",
                                    file.file,
                                    escaped_text(&error)
                                ));
                            }
                        }
                        return true;
                    }
                    let rebuilt = file.availability == HemAvailability::Rebuilt;
                    let loaded = hem_run::Helper::of(rebuilt).and_then(|helper| {
                        LoadingSession::start(&helper, &file.path, &[], &policy)
                    });
                    match loaded {
                        Ok(session) => {
                            *stage = session.stage();
                            *loading = Some(Box::new(session));
                        }
                        // The helper did not start, which says nothing about
                        // the module.
                        Err(error) if purpose == Purpose::Info => {
                            picker.hem = None;
                            self.hem
                                .record_withheld(&file.path, "the helper did not start");
                            info = Some((
                                file.path.clone(),
                                Some(format!("Not loaded: {}", escaped_text(&error))),
                            ));
                        }
                        Err(error) => {
                            picker.hem = None;
                            picker.error = Some(format!(
                                "{}: {}; the document is unchanged",
                                file.file,
                                escaped_text(&error)
                            ));
                        }
                    }
                    break 'starting true;
                }
                let advanced = loading
                    .as_mut()
                    .expect("the loading session was checked")
                    .poll(STEP);
                match advanced {
                    Ok(Some(mut session)) => {
                        let peer_only = session.peer_only;
                        self.hem.record_dep(&file.path, session.module.dep);
                        self.hem.record_registration(
                            &file.path,
                            session.module.clone(),
                            Some(sha256.clone()),
                            peer_only,
                        );
                        if purpose == Purpose::Info || peer_only {
                            // Registered; nothing calls an entry point.
                            let unloaded = session
                                .unload()
                                .err()
                                .map(|error| format!("unload: {error}"));
                            picker.hem = None;
                            if purpose == Purpose::Info {
                                info = Some((file.path.clone(), unloaded));
                            } else {
                                picker.error = Some(format!(
                                    "{}: {}: {}; the document is unchanged",
                                    file.file,
                                    escaped_text(&session.module.short_name),
                                    wire::PEER_ONLY
                                ));
                            }
                        } else {
                            match HemRun::start_loaded(
                                &file,
                                &mut self.editor,
                                &document,
                                &path,
                                session,
                                0,
                                stamp.take(),
                            ) {
                                Ok(run) => {
                                    picker.hem = Some(Box::new(HemDialog::Running(Box::new(run))))
                                }
                                Err((error, resident)) => {
                                    self.hem.resident.extend(resident.map(|resident| *resident));
                                    picker.hem = None;
                                    picker.error = Some(format!(
                                        "{}: {}; the document is unchanged",
                                        file.file,
                                        escaped_text(&error)
                                    ));
                                }
                            }
                        }
                    }
                    Ok(None) => {
                        let next_stage = loading
                            .as_ref()
                            .expect("the loading session was checked")
                            .stage();
                        let seconds = started.elapsed().as_secs();
                        let changed = *stage != next_stage || *shown != seconds;
                        *stage = next_stage;
                        *shown = seconds;
                        return changed;
                    }
                    Err(error) => {
                        if let Some(loading) = loading.as_ref() {
                            self.hem.record_dep(&file.path, loading.dep());
                        }
                        picker.hem = None;
                        if purpose == Purpose::Info {
                            info = Some((file.path.clone(), None));
                        } else {
                            picker.error = Some(format!(
                                "{}: {}; the document is unchanged",
                                file.file,
                                escaped_text(&error)
                            ));
                        }
                        self.hem.record_load_error(&file.path, error);
                    }
                }
                true
            }
            HemDialog::Running(run) if run.asking.is_none() => match step(run, &mut self.editor) {
                Stepped::Working => {
                    let seconds = run.started.elapsed().as_secs();
                    std::mem::replace(&mut run.shown, seconds) != seconds
                }
                Stepped::Asking => true,
                Stepped::Peer(short_name) => {
                    self.want_peer(short_name);
                    true
                }
                Stepped::Returned(returned) => {
                    self.finish_hem(Some(returned), None);
                    true
                }
                Stepped::Failed(reason) => {
                    self.finish_hem(None, Some(reason));
                    true
                }
            },
            _ => false,
        };
        if let Some((module, note)) = info {
            self.show_hem_info(&module, note);
        }
        changed
    }

    /// Answers a module that asked for a module that is not loaded. A file in
    /// the folder whose name without `.hem` is the short name, ignoring ASCII
    /// case, loads at once with a grant; otherwise the user decides.
    fn want_peer(&mut self, short_name: String) {
        let running = match self.hem_dialog() {
            Some(HemDialog::Running(run)) => run.module.clone(),
            _ => return,
        };
        let candidate = self
            .hem
            .files
            .iter()
            .find(|file| {
                file.path != running
                    && file.availability != HemAvailability::Rebuilt
                    && Path::new(&file.file)
                        .file_stem()
                        .is_some_and(|stem| stem.eq_ignore_ascii_case(&short_name))
            })
            .cloned();
        let checked = candidate.map(|mut file| {
            match read_module(&file.path, &file.file, &self.hem.policy, false) {
                Ok((sha256, _, _, availability)) => {
                    file.availability = availability;
                    Ok((sha256, file))
                }
                Err(error) => Err(error),
            }
        });
        let granted = match &checked {
            Some(Ok((sha256, _))) => self.hem.granted(sha256),
            _ => false,
        };
        let Some(HemDialog::Running(run)) = self.hem_dialog() else {
            return;
        };
        let reply = match checked {
            None => {
                run.gateway.notes.push(format!(
                    "it asked for the module \"{short_name}\"; no file in the Hem folder has that name"
                ));
                no_peer()
            }
            Some(Err(error)) => {
                run.gateway.notes.push(error);
                no_peer()
            }
            Some(Ok((_, file))) if granted => load_peer(&file),
            Some(Ok((sha256, file))) => {
                run.asking = Some(Asking::Peer {
                    short_name,
                    file,
                    sha256,
                });
                return;
            }
        };
        if let Err(error) = run.session.reply(reply) {
            self.finish_hem(None, Some(format!("cannot reach the helper: {error}")));
        }
    }

    /// Ends a run and shows its review, or the reason it failed.
    fn finish_hem(&mut self, returned: Option<Returned>, mut failure: Option<String>) {
        let Some(super::Dialog::Extensions(picker)) = &mut self.dialog else {
            return;
        };
        let Some(HemDialog::Running(run)) = picker.hem.take().map(|dialog| *dialog) else {
            return;
        };
        let mut run = *run;
        // A helper that stops on an error also sends it as a note. Show it
        // once, as the reason.
        if let Some(reason) = &failure {
            run.gateway.notes.remove_latest(reason);
        }
        if returned.is_some_and(|returned| returned.result >= 0)
            && let Some(bytes) = run.session.take_document_output()
            && let Err(reason) = run.gateway.stage_document_output(&self.editor, bytes)
        {
            failure = Some(reason);
        }
        let document_mtime = returned
            .is_some_and(|returned| returned.result >= 0)
            .then(|| run.session.take_document_mtime())
            .flatten();
        self.hem.repaint = cfg!(windows);
        let hooks = returned.map_or(0, |returned| returned.hooks) | run.hooks;
        let passed = returned.is_some() && hooks & PASSED_HOOKS != 0;
        let resident = passed && self.hem.resident.len() < MAX_RESIDENT;
        if hooks != 0 {
            run.gateway
                .notes
                .push(hook_note(hooks, resident, returned.is_some()));
        }
        if passed && !resident {
            run.gateway.notes.push(format!(
                "at most {MAX_RESIDENT} modules stay loaded, so it was unloaded"
            ));
        }
        if returned.is_some() && !resident {
            let unloaded = run.session.unload();
            for note in std::mem::take(&mut run.session.unload_notes) {
                run.gateway.notes.push(note);
            }
            if let Err(reason) = unloaded {
                run.gateway.notes.push(format!("unload: {reason}"));
            }
        } else if returned.is_none() {
            run.session.stop();
        }
        for (name, result) in std::mem::take(&mut run.session.gates) {
            if result != status::OK {
                run.gateway.notes.push(format!(
                    "it asked for the module {name:?}, which is not loaded here"
                ));
            }
        }
        // The counters of this run, kept after its helper ends. A run that
        // stopped without them leaves none, rather than the last run's.
        self.hem.record_memory(&run.module, run.session.memory);
        let owner = owner(&run.session.module.short_name);
        if resident {
            self.hem.resident.push(Resident {
                path: run.module.clone(),
                name: run.name.clone(),
                session: run.session,
                hooks,
            });
        }
        let completed = failure.is_none() && returned.is_some_and(|returned| returned.result >= 0);
        let outcome = match (&failure, returned) {
            (Some(reason), _) => reason.clone(),
            (None, Some(returned)) if returned.result >= 0 => "OK".into(),
            (None, Some(returned)) => format!("returned {}", returned.result),
            (None, None) => "stopped".into(),
        };
        self.hem.record_result(&run.module, outcome);
        if completed {
            self.hem.console_input.extend(run.console_input.drain(..));
        }
        let copied = if completed {
            run.clipboard
                .take()
                .and_then(|(_, text)| match clipboard::write(&text) {
                    Ok(_) => Some(text.len()),
                    Err(reason) => {
                        run.gateway
                            .notes
                            .push(format!("cannot set the clipboard: {reason}"));
                        None
                    }
                })
        } else {
            None
        };
        // XorBlock and PeEntryPointHere ask for a reload after writing
        // through the gateway, and even when canceled. The stamp shows whether
        // the file changed, so the request alone does not count. When it
        // cannot tell, the file is read again and the writes are dropped,
        // since they may describe bytes that are no longer there.
        let on_disk = run
            .stamp
            .as_ref()
            .map_or(FileCheck::Unchanged, |stamp| stamp.check(&run.path))
            .outcome(run.gateway.wrote());
        let mut reread = on_disk.stale;
        for note in on_disk.notes {
            run.gateway.notes.push(note);
        }
        let mut error = None;
        let proposal = if reread {
            None
        } else if completed {
            match run.gateway.proposal(&mut self.editor) {
                Ok(proposal) => proposal,
                Err(reason) => {
                    error = Some(reason);
                    None
                }
            }
        } else {
            if run.gateway.wrote() {
                run.gateway
                    .notes
                    .push("its writes were discarded".to_owned());
            }
            None
        };
        if let Some(modified_unix_nanos) = document_mtime {
            if proposal.is_some() {
                error = Some("the module combined a file-time change with a byte edit".into());
            } else if !completed {
                run.gateway
                    .notes
                    .push("its file-time change was discarded".to_owned());
            } else {
                match hem_run::apply_document_mtime(
                    &run.path,
                    run.stamp.as_ref(),
                    modified_unix_nanos,
                ) {
                    Ok(()) => {
                        reread = true;
                        run.gateway
                            .notes
                            .push("the file's modification time was updated".to_owned());
                    }
                    Err(reason) => error = Some(reason),
                }
            }
        }
        let labels = std::mem::take(&mut run.gateway.labels);
        let (labels, colors) = if completed {
            (labels.labels, labels.colors)
        } else {
            (Vec::new(), Vec::new())
        };
        let outcome = match (returned, &failure) {
            (_, Some(reason)) => format!("Stopped: {reason}"),
            (Some(returned), None) if returned.result < 0 => format!(
                "Failed: {}",
                hem_run::failure(returned.result, run.gateway.error.as_deref())
            ),
            (Some(_), None) => "Completed".to_owned(),
            (None, None) => "Stopped".to_owned(),
        };
        if let Some(returned) = returned {
            if let Some(mode) = returned.mode() {
                let _ = self.editor.dispatch(Command::SetMode(mode));
            }
            if let Some(offset) = returned.offset()
                && let Err(error) = self.editor.dispatch(Command::Goto(offset))
            {
                run.gateway
                    .notes
                    .push(format!("cannot go to the offset: {error}"));
            }
        }
        let quiet = proposal.is_none()
            && labels.is_empty()
            && colors.is_empty()
            && !reread
            && copied.is_none();
        let notes = run.gateway.notes.lines();
        if completed && copied.is_some() && notes.is_empty() && error.is_none() {
            self.dialog = None;
            self.notice(format!(
                "{}: copied {} bytes to the clipboard",
                run.name,
                copied.unwrap_or_default()
            ));
            return;
        }
        if quiet && completed && notes.is_empty() && error.is_none() {
            self.dialog = None;
            self.notice(format!(
                "{}: completed; the document is unchanged",
                run.name
            ));
            return;
        }
        let mut review = HemReview {
            name: run.name,
            owner,
            revision: run.revision,
            outcome,
            proposal,
            labels,
            colors,
            notes,
            marked: false,
            kept: false,
            error,
            reread,
        };
        // HIEW shows a module's colors and names at once. They show here too,
        // until the document changes or F3 clears them; F4 keeps them.
        if review.has_results() {
            mark_results(&mut review, &mut self.editor);
        }
        picker.hem = Some(Box::new(HemDialog::Review(Box::new(review))));
    }

    /// Keys while a module dialog is open. Returns `None` when the dialog
    /// is not one of a module.
    pub(super) fn hem_key(&mut self, key: KeyEvent) -> Option<UiAction> {
        let after = {
            let Some(super::Dialog::Extensions(picker)) = &mut self.dialog else {
                return None;
            };
            let dialog = picker.hem.as_deref_mut()?;
            match dialog {
                HemDialog::Consent {
                    file,
                    sha256,
                    purpose,
                    ..
                } => match key.code {
                    KeyCode::F(5) if key.modifiers.contains(KeyModifiers::ALT) => After::Grant {
                        file: file.clone(),
                        sha256: sha256.clone(),
                        purpose: *purpose,
                    },
                    KeyCode::F(5) => After::Start(file.clone(), *purpose, sha256.clone()),
                    KeyCode::F(8) | KeyCode::Esc if *purpose == Purpose::Info => {
                        After::Info(file.path.clone(), "loading was declined")
                    }
                    KeyCode::F(8) | KeyCode::Esc => {
                        After::Close(format!("{}: not loaded", file.file))
                    }
                    _ => After::Nothing,
                },
                HemDialog::Starting {
                    file,
                    loading,
                    purpose,
                    ..
                } if matches!(key.code, KeyCode::F(8) | KeyCode::Esc) => After::CancelStart {
                    file: file.clone(),
                    loading: loading.take(),
                    purpose: *purpose,
                },
                HemDialog::Starting { .. } => After::Nothing,
                HemDialog::Running(run) => match &mut run.asking {
                    Some(Asking::Peer { file, sha256, .. })
                        if key.code == KeyCode::F(5)
                            && key.modifiers.contains(KeyModifiers::ALT) =>
                    {
                        After::GrantPeer {
                            file: file.clone(),
                            sha256: sha256.clone(),
                        }
                    }
                    Some(asking) => match asking.key(key) {
                        Ok(Some(reply)) => {
                            run.asking = None;
                            run.answer = Some(reply);
                            picker.error = None;
                            After::Nothing
                        }
                        Ok(None) => After::Nothing,
                        Err(problem) => {
                            picker.error = Some(problem.to_owned());
                            After::Nothing
                        }
                    },
                    None if key.code == KeyCode::Esc && run.break_requested => {
                        After::Finish("you stopped the module".into())
                    }
                    None if key.code == KeyCode::Esc => {
                        run.break_requested = true;
                        After::Nothing
                    }
                    None => After::Nothing,
                },
                HemDialog::Review(review) => match (key.code, key.modifiers) {
                    (KeyCode::F(3), KeyModifiers::NONE) if review.has_results() => {
                        if review.marked {
                            self.editor.clear_extension_marks(Some(&review.owner));
                            review.marked = false;
                        } else {
                            mark_results(review, &mut self.editor);
                        }
                        After::Nothing
                    }
                    (KeyCode::F(4), KeyModifiers::NONE) if review.has_results() => {
                        self.annotation_visit.dirty |= keep_results(review, &mut self.editor);
                        After::Nothing
                    }
                    (KeyCode::F(5), KeyModifiers::NONE) if review.proposal.is_some() => {
                        match review.proposal.take() {
                            Some(edit) => After::Apply(edit, review.name.clone()),
                            None => After::Nothing,
                        }
                    }
                    (KeyCode::F(8) | KeyCode::Esc | KeyCode::Enter, KeyModifiers::NONE)
                        if review.reread =>
                    {
                        After::Reread
                    }
                    (KeyCode::F(8) | KeyCode::Esc | KeyCode::Enter, KeyModifiers::NONE) => {
                        let message = match (&review.proposal, review.kept) {
                            (Some(_), true) => "edit discarded; its results kept",
                            (Some(_), false) => "edit discarded; the document is unchanged",
                            (None, true) => "its results kept",
                            (None, false) => "the document is unchanged",
                        };
                        After::Close(format!("{}: {message}", review.name))
                    }
                    _ => After::Nothing,
                },
            }
        };
        match after {
            After::Nothing => {}
            After::Grant {
                file,
                sha256,
                purpose,
            } => match self.hem.grant(&sha256, &file.file) {
                Ok(()) => self.set_hem(HemDialog::starting(file, purpose, sha256)),
                Err(error) => self.set_picker_error(error),
            },
            After::Start(file, purpose, sha256) => {
                self.set_hem(HemDialog::starting(file, purpose, sha256));
            }
            After::GrantPeer { file, sha256 } => {
                let granted = self.hem.grant(&sha256, &file.file);
                if let Some(HemDialog::Running(run)) = self.hem_dialog() {
                    if let Err(error) = granted {
                        run.gateway.notes.push(error);
                    }
                    run.asking = None;
                    run.answer = Some(load_peer(&file));
                }
            }
            After::CancelStart {
                file,
                loading,
                purpose,
            } => {
                if let Some(loading) = loading {
                    (*loading).cancel();
                }
                if purpose == Purpose::Info {
                    self.hem.record_withheld(&file.path, "loading was canceled");
                    self.show_hem_info(&file.path, None);
                } else {
                    self.close_hem(format!(
                        "{}: loading canceled; the document is unchanged",
                        file.file
                    ));
                }
            }
            After::Info(module, withheld) => {
                self.hem.record_withheld(&module, withheld);
                self.show_hem_info(&module, None);
            }
            After::Close(message) => self.close_hem(message),
            After::Reread => {
                self.dialog = None;
                return Some(UiAction::NavigateFile(FileNavigation::Reload));
            }
            After::Finish(reason) => self.finish_hem(None, Some(reason)),
            After::Apply(edit, name) => {
                match self.stage_edit(|editor| editor.apply_extension_edit(&edit)) {
                    Ok(()) => {
                        self.dialog = None;
                        self.notice(format!("{}; from {name}", edit.staged()));
                    }
                    Err(error) => {
                        if let Some(HemDialog::Review(review)) = self.hem_dialog() {
                            review.proposal = Some(edit);
                            review.error = Some(error);
                        }
                    }
                }
            }
        }
        Some(UiAction::Continue)
    }

    fn set_hem(&mut self, dialog: HemDialog) {
        if let Some(super::Dialog::Extensions(picker)) = &mut self.dialog {
            picker.hem = Some(Box::new(dialog));
        }
    }

    fn set_picker_error(&mut self, error: String) {
        if let Some(super::Dialog::Extensions(picker)) = &mut self.dialog {
            picker.error = Some(error);
        }
    }

    /// Closes the module dialog and returns to the catalog with a message.
    fn close_hem(&mut self, message: String) {
        if let Some(super::Dialog::Extensions(picker)) = &mut self.dialog {
            picker.hem = None;
            picker.error = Some(message);
        }
    }
}

/// What a key in a module dialog leads to, once the dialog is no longer
/// borrowed.
enum After {
    Nothing,
    Grant {
        file: HemFile,
        sha256: String,
        purpose: Purpose,
    },
    /// Load a peer and always allow its file.
    GrantPeer {
        file: HemFile,
        sha256: String,
    },
    Start(HemFile, Purpose, String),
    CancelStart {
        file: HemFile,
        loading: Option<Box<LoadingSession>>,
        purpose: Purpose,
    },
    /// Show Info for a module that was not loaded, with why.
    Info(PathBuf, &'static str),
    Close(String),
    /// Close the review and read the file again.
    Reread,
    Finish(String),
    Apply(ProposedEdit, String),
}

/// What the review says about a module that replaced console functions in
/// the imports of the helper's program, as CURSOR and KBD_CYR do in HIEW's.
fn hook_note(hooks: u32, resident: bool, returned: bool) -> String {
    let names = wire::hook_names(hooks).join(" and ");
    let unpassed = wire::hook_names(hooks & !PASSED_HOOKS).join(" and ");
    let mut note = format!("it replaced {names} in the imports of the program");
    if resident {
        let passed = match (
            hooks & wire::HOOK_WRITE_OUTPUT_W != 0,
            hooks & wire::HOOK_READ_INPUT_A != 0,
        ) {
            (true, true) => "every screen and every key pass",
            (true, false) => "every screen passes",
            _ => "every key passes",
        };
        note.push_str(&format!(
            ", as in HIEW: it stays loaded until the editor exits, and {passed} through it"
        ));
        if !unpassed.is_empty() {
            note.push_str(&format!("; neither HIEW nor the editor calls {unpassed}"));
        }
    } else if returned && !unpassed.is_empty() && hooks & PASSED_HOOKS == 0 {
        note.push_str(&format!(
            "; neither HIEW nor the editor calls {unpassed}, so it was unloaded"
        ));
    }
    note
}

/// The owner of a module's annotations: `hem:` and its short name, in the
/// printable ASCII and length that annotations accept.
fn owner(short_name: &str) -> String {
    let name: String = short_name
        .chars()
        .map(|char| {
            if (' '..='~').contains(&char) {
                char
            } else {
                '_'
            }
        })
        .take(15)
        .collect();
    if name.is_empty() {
        "hem:_".to_owned()
    } else {
        format!("hem:{name}")
    }
}

impl HemReview {
    fn has_results(&self) -> bool {
        !self.labels.is_empty() || !self.colors.is_empty()
    }

    /// The names and comments at their bytes, then the colored ranges, which
    /// have no label.
    fn marks(&self) -> Vec<ExtensionMark> {
        let labels = self.labels.iter().map(|label| ExtensionMark {
            range: FileRange {
                offset: hiewbie_core::FileOffset::new(label.offset),
                len: 1,
            },
            label: label.text.clone(),
            is_name: !label.comment,
            color: None,
        });
        let colors = self.colors.iter().map(|colored| ExtensionMark {
            range: FileRange {
                offset: hiewbie_core::FileOffset::new(colored.offset),
                len: u64::from(colored.length),
            },
            label: String::new(),
            is_name: false,
            color: Some(colored.color),
        });
        labels.chain(colors).collect()
    }
}

/// Shows the module's names, comments and colors in the views.
fn mark_results<S: ByteSource>(review: &mut HemReview, editor: &mut hiewbie_core::Editor<S>) {
    let Some(revision) = review.revision.clone() else {
        review.error = Some("The document has no revision to bind the results to".into());
        return;
    };
    match editor.set_extension_marks(&review.owner, revision, review.marks()) {
        Ok(()) => review.marked = true,
        Err(error) => review.error = Some(error.to_string()),
    }
}

/// Keeps or drops the module's names, comments and colors as its own
/// annotations. Returns whether the annotations changed, so that leaving
/// asks to save them.
fn keep_results<S: ByteSource>(
    review: &mut HemReview,
    editor: &mut hiewbie_core::Editor<S>,
) -> bool {
    let Some(revision) = review.revision.clone() else {
        review.error = Some("The document has no revision to bind the results to".into());
        return false;
    };
    match editor.toggle_extension_findings(&review.owner, revision, review.marks()) {
        Ok(kept) => {
            review.kept = matches!(kept, KeptFindings::Added { .. }) && kept.changed();
            review.error = Some(kept.summary());
            kept.changed()
        }
        Err(error) => {
            review.error = Some(error.to_string());
            false
        }
    }
}

/// Serves the gateway until the module asks the user, returns, fails, or
/// a moment passes.
fn step<S: ByteSource>(run: &mut HemRun, editor: &mut hiewbie_core::Editor<S>) -> Stepped {
    if let Some(answer) = run.answer.take()
        && let Err(error) = run.session.reply(answer)
    {
        return Stepped::Failed(format!("cannot reach the helper: {error}"));
    }
    let until = Instant::now() + STEP;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let Some(event) = run.session.next(left) else {
            return Stepped::Working;
        };
        match event {
            Event::Message(FromHelper::Request(request)) => {
                let reply = match run.gateway.serve(editor, request) {
                    Served::Reply(reply) => reply,
                    Served::User(Request::WaitOpen { text }) => {
                        run.waiting = Some(text);
                        Reply::Status(status::OK)
                    }
                    Served::User(Request::WaitClose) => {
                        run.waiting = None;
                        Reply::Status(status::OK)
                    }
                    Served::User(Request::KeyBreak) => {
                        let mut stop = std::mem::take(&mut run.break_requested);
                        if !stop && std::mem::take(&mut run.escape_waiting) {
                            run.escape_taken = true;
                            stop = true;
                        }
                        Reply::Status(if stop { status::KEY_BREAK } else { status::OK })
                    }
                    // The folder and the grants decide; the caller has them.
                    Served::User(Request::Peer { short_name }) => {
                        return Stepped::Peer(short_name);
                    }
                    Served::User(request) => match Asking::new(request) {
                        Ok(asking) => {
                            run.asking = Some(asking);
                            return Stepped::Asking;
                        }
                        Err(other) => {
                            run.gateway
                                .notes
                                .push(format!("the editor cannot answer {other:?}"));
                            Reply::Status(status::ERROR)
                        }
                    },
                };
                if let Err(error) = run.session.reply(reply) {
                    return Stepped::Failed(format!("cannot reach the helper: {error}"));
                }
            }
            Event::Message(FromHelper::Note(note)) => run.gateway.notes.push(note),
            Event::Message(FromHelper::Clipboard { format, bytes }) => {
                match hem_run::clipboard_text(format, &bytes) {
                    Ok(text) => {
                        let priority = match format {
                            13 => 3,
                            7 => 2,
                            _ => 1,
                        };
                        if run
                            .clipboard
                            .as_ref()
                            .is_none_or(|(current, _)| priority > *current)
                        {
                            run.clipboard = Some((priority, text));
                        }
                    }
                    Err(note) => run.gateway.notes.push(note),
                }
            }
            Event::Message(FromHelper::ConsoleInput { records }) => {
                if run.console_input.len().saturating_add(records.len()) > wire::MAX_CONSOLE_KEYS {
                    return Stepped::Failed("the module sent too many console keys".into());
                }
                run.console_input.extend(records);
            }
            Event::Message(FromHelper::Hooked { hooks }) => run.hooks |= hooks,
            Event::Message(FromHelper::GateRequested { short_name, result }) => {
                run.session.gates.push((short_name, result));
            }
            Event::Message(FromHelper::Returned {
                result,
                actions,
                offset,
                mode,
                hooks,
                ..
            }) => {
                return Stepped::Returned(Returned {
                    result,
                    actions,
                    offset,
                    mode,
                    hooks,
                });
            }
            Event::Message(other) => {
                return Stepped::Failed(format!("the helper sent {other:?} during the run"));
            }
            Event::Ended(reason) => return Stepped::Failed(reason),
        }
        if Instant::now() >= until {
            return Stepped::Working;
        }
    }
}

/// Show the module's actual function keys while its menu or window owns input.
/// The generic extension catalog has different actions and must not cover
/// these labels.
pub(super) fn named_keys(dialog: &HemDialog) -> Vec<NamedKey> {
    let named = |slot, modifiers, label: &str, description: &str| NamedKey {
        key: KeyEvent::new(KeyCode::F(slot), modifiers),
        label: label.into(),
        description: description.into(),
        available: true,
    };
    let load = |refusal: &str| {
        vec![
            named(5, KeyModifiers::NONE, "Once", "Load this file once"),
            named(
                5,
                KeyModifiers::ALT,
                "Always",
                "Load this file now and every later time",
            ),
            named(8, KeyModifiers::NONE, "Deny", refusal),
        ]
    };
    match dialog {
        HemDialog::Consent { .. } => load("Do not load it"),
        HemDialog::Running(run) => match &run.asking {
            Some(Asking::Menu { keys, .. } | Asking::Window { keys, .. }) => {
                named_module_keys(keys)
            }
            Some(Asking::Peer { .. }) => load("Tell the module that its peer was not found"),
            _ => Vec::new(),
        },
        HemDialog::Starting { .. } => Vec::new(),
        HemDialog::Review(review) => {
            let mut keys = Vec::new();
            if review.has_results() {
                keys.push(if review.marked {
                    named(
                        3,
                        KeyModifiers::NONE,
                        "Clear",
                        "Remove the results from the views",
                    )
                } else {
                    named(
                        3,
                        KeyModifiers::NONE,
                        "Show",
                        "Show the results in the views",
                    )
                });
                keys.push(if review.kept {
                    named(
                        4,
                        KeyModifiers::NONE,
                        "Remove",
                        "Remove the results from Names",
                    )
                } else {
                    named(4, KeyModifiers::NONE, "Keep", "Add the results to Names")
                });
            }
            if review.proposal.is_some() {
                keys.push(named(
                    5,
                    KeyModifiers::NONE,
                    "Apply",
                    "Apply the proposed edit",
                ));
            }
            keys
        }
    }
}

fn named_module_keys(keys: &Keys) -> Vec<NamedKey> {
    let modifiers = [
        KeyModifiers::NONE,
        KeyModifiers::ALT,
        KeyModifiers::CONTROL,
        KeyModifiers::SHIFT,
    ];
    keys.iter()
        .zip(modifiers)
        .flat_map(|(row, modifiers)| {
            row.iter().flat_map(move |row| {
                row.keys
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, (pressable, label))| {
                        if !*pressable || label.trim().is_empty() {
                            return None;
                        }
                        Some(NamedKey {
                            key: KeyEvent::new(KeyCode::F((index + 1) as u8), modifiers),
                            label: label.trim().to_owned(),
                            description: "Module action".into(),
                            available: true,
                        })
                    })
            })
        })
        .collect()
}

fn menu_window(lines: &[String], selected: usize, limit: usize) -> (usize, &[String]) {
    let first = selected
        .saturating_sub(limit / 2)
        .min(lines.len().saturating_sub(limit));
    let last = (first + limit).min(lines.len());
    (first, &lines[first..last])
}

fn render_menu(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    lines: &[String],
    width: i32,
    selected: usize,
    error: Option<&str>,
) {
    let visible = MENU_LINES
        .min(usize::from(area.height.saturating_sub(8)))
        .saturating_sub(usize::from(error.is_some()))
        .max(1);
    let (first, shown) = menu_window(lines, selected, visible);
    let content_width = usize::try_from(width)
        .ok()
        .filter(|width| *width > 0)
        .unwrap_or_else(|| {
            shown
                .iter()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(0)
        })
        .max(title.chars().count());
    let outer_width = u16::try_from(content_width.saturating_add(6))
        .unwrap_or(u16::MAX)
        .min(area.width);
    let outer_height = u16::try_from(shown.len().saturating_add(4 + usize::from(error.is_some())))
        .unwrap_or(u16::MAX)
        .min(area.height);
    let surface = dialog_surface_layout(
        frame,
        area,
        outer_width,
        outer_height,
        Line::from(format!(" {} ", escaped_text(title))).centered(),
        HEM_MENU_PANEL,
    );
    let body = surface.content.inner(Margin::new(1, 0));
    for (index, line) in shown.iter().enumerate() {
        let style = if first + index == selected {
            FOCUSED_ROW
        } else {
            HEM_MENU_TEXT
        };
        frame.render_widget(
            Paragraph::new(escaped_text(line)).style(style),
            row(body, index as u16),
        );
    }
    if let Some(error) = error {
        frame.render_widget(
            Paragraph::new(escaped_text(error)).style(HEM_MENU_PANEL),
            row(body, shown.len() as u16),
        );
    }
}

/// HIEW 8.63 marks a line wider than its window with this sign in the right
/// margin.
pub(super) const CLIPPED: &str = "\u{25ba}";

/// A HEM Window as HIEW 8.63 draws it: a gray panel as wide as the longest
/// line, as many lines as the screen has rows less eight, and the current line
/// in bright white. The module's function keys are on the bottom bar.
fn render_window(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    lines: &[String],
    width: i32,
    scroll: &ListScroll,
    error: Option<&str>,
) {
    let visible = lines
        .len()
        .max(1)
        .min(usize::from(area.height.saturating_sub(8)))
        .saturating_sub(usize::from(error.is_some()))
        .max(1);
    let top = scroll.fit(visible, lines.len());
    let shown = &lines[top.min(lines.len())..(top + visible).min(lines.len())];
    let cells = |text: &str| ratatui::text::Span::raw(text).width();
    let content_width = usize::try_from(width)
        .ok()
        .filter(|width| *width > 0)
        .unwrap_or_else(|| {
            lines
                .iter()
                .map(|line| cells(&escaped_text(line)))
                .max()
                .unwrap_or(0)
        })
        .max(cells(title.trim()) + 2);
    let outer_width = u16::try_from(content_width.saturating_add(8))
        .unwrap_or(u16::MAX)
        .min(area.width.saturating_sub(8))
        .max(12);
    let outer_height = u16::try_from(visible.saturating_add(4 + usize::from(error.is_some())))
        .unwrap_or(u16::MAX)
        .min(area.height);
    let surface = dialog_surface_layout(
        frame,
        area,
        outer_width,
        outer_height,
        Line::from(format!(" {} ", escaped_text(title.trim()))).centered(),
        PANEL,
    );
    let body = surface.content.inner(Margin::new(1, 0));
    let current = Style::new().fg(Color::White).bg(Color::Gray);
    for (index, line) in shown.iter().enumerate() {
        let style = if top + index == scroll.current {
            current
        } else {
            PANEL
        };
        let text = escaped_text(line);
        let target = row(body, index as u16);
        frame.render_widget(Paragraph::new(text.as_str()).style(style), target);
        if cells(&text) > usize::from(body.width) && target.right() < surface.content.right() {
            frame.render_widget(
                Paragraph::new(CLIPPED).style(PANEL),
                Rect::new(target.right(), target.y, 1, 1),
            );
        }
    }
    if let Some(error) = error {
        frame.render_widget(
            Paragraph::new(escaped_text(error)).style(PANEL),
            row(body, shown.len() as u16),
        );
    }
}

/// A HEM Message is an answer prompt, not a generic extension notification.
/// The licensed HIEW 8.63 PE Entrypoint Here observation shows a compact red
/// window with the module name and its literal `[y/n]` choices.
fn render_message(frame: &mut Frame<'_>, area: Rect, title: &str, text: &str, error: Option<&str>) {
    let lines: Vec<String> = text.lines().take(DIALOG_LINES).map(escaped_text).collect();
    let content_width = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0)
        .max(escaped_text(title).chars().count());
    let outer_width = u16::try_from(content_width.saturating_add(8))
        .unwrap_or(u16::MAX)
        .max(42)
        .min(area.width);
    let outer_height = u16::try_from(
        lines
            .len()
            .max(1)
            .saturating_add(4 + usize::from(error.is_some())),
    )
    .unwrap_or(u16::MAX)
    .min(area.height.saturating_sub(2));
    let surface = dialog_surface_layout(
        frame,
        area,
        outer_width,
        outer_height,
        Line::from(format!(" {} ", escaped_text(title))).centered(),
        ERROR_PANEL,
    );
    let body = surface.content;
    for (index, line) in lines.iter().enumerate() {
        frame.render_widget(
            Paragraph::new(line.as_str()).centered().style(ERROR_PANEL),
            row(body, index as u16),
        );
    }
    if let Some(error) = error {
        frame.render_widget(
            Paragraph::new(escaped_text(error))
                .centered()
                .style(ERROR_PANEL),
            row(body, lines.len() as u16),
        );
    }
}

/// Splits `text` at spaces into rows of at most `columns` cells and cuts a
/// word that is wider than a row. Text beyond [`WRAPPED_ROWS`] rows is
/// replaced with "..." at the end of the last row.
fn wrapped_rows(text: &str, columns: usize) -> Vec<String> {
    use unicode_segmentation::UnicodeSegmentation;
    let columns = columns.max(4);
    let cells = |text: &str| ratatui::text::Span::raw(text).width();
    let mut rows: Vec<String> = Vec::new();
    let mut current = String::new();
    'words: for mut word in text.split(' ') {
        loop {
            if rows.len() > WRAPPED_ROWS {
                break 'words;
            }
            let gap = usize::from(!current.is_empty());
            if cells(&current) + gap + cells(word) <= columns {
                if gap == 1 {
                    current.push(' ');
                }
                current.push_str(word);
                break;
            }
            if !current.is_empty() {
                rows.push(std::mem::take(&mut current));
                continue;
            }
            let mut used = 0;
            let mut end = 0;
            for (index, grapheme) in word.grapheme_indices(true) {
                used += cells(grapheme);
                if used > columns {
                    break;
                }
                end = index + grapheme.len();
            }
            if end == 0 {
                end = word.graphemes(true).next().map_or(word.len(), str::len);
            }
            rows.push(word[..end].to_owned());
            word = &word[end..];
            if word.is_empty() {
                break;
            }
        }
    }
    if !current.is_empty() || rows.is_empty() {
        rows.push(current);
    }
    if rows.len() > WRAPPED_ROWS {
        rows.truncate(WRAPPED_ROWS);
        let last = &mut rows[WRAPPED_ROWS - 1];
        while cells(last) + 3 > columns {
            last.pop();
        }
        last.push_str("...");
    }
    rows
}

fn message_title<'a>(title: &'a str, short_name: &'a str) -> &'a str {
    if title.trim().is_empty() {
        short_name
    } else {
        title
    }
}

/// Draws the dialog of a module over the catalog.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, dialog: &HemDialog, error: Option<&str>) {
    if let HemDialog::Running(run) = dialog
        && !run.lends_console()
        && let Some(Asking::Menu {
            title,
            lines,
            width,
            selected,
            ..
        }) = &run.asking
    {
        render_menu(frame, area, title, lines, *width, *selected, error);
        return;
    }
    if let HemDialog::Running(run) = dialog
        && !run.lends_console()
        && let Some(Asking::Window {
            title,
            lines,
            width,
            scroll,
            ..
        }) = &run.asking
    {
        render_window(frame, area, title, lines, *width, scroll, error);
        return;
    }
    if let HemDialog::Running(run) = dialog
        && !run.lends_console()
        && let Some(Asking::Message { title, text }) = &run.asking
    {
        let title = message_title(title, &run.session.module.short_name);
        render_message(frame, area, title, text, error);
        return;
    }
    let mut body_lines: Vec<(String, bool)> = Vec::new();
    // The surface keeps an inset and a border on each side, and the body a
    // margin of one cell; see `dialog_surface_layout`.
    let surface_columns = DIALOG_COLUMNS.min(area.width);
    let text_columns =
        usize::from(surface_columns.saturating_sub(if surface_columns >= 27 { 8 } else { 6 }));
    let mut field: Option<&TextField> = None;
    let title = match dialog {
        HemDialog::Consent {
            file,
            purpose,
            sha256,
            resources,
            without_dep,
        } => {
            #[cfg(windows)]
            let _ = resources;
            body_lines.push((
                match purpose {
                    Purpose::Run => format!("Run the HEM module {}?", file.file),
                    Purpose::Info => format!("Load HEM module {} to retrieve metadata?", file.file),
                },
                false,
            ));
            let path: Vec<char> = escaped_text(&file.path.display().to_string())
                .chars()
                .collect();
            for part in path.chunks(PATH_COLUMNS).take(3) {
                body_lines.push((format!("  {}", part.iter().collect::<String>()), false));
            }
            body_lines.push(("  SHA-256".into(), false));
            body_lines.push((format!("  {sha256}"), false));
            #[cfg(not(windows))]
            body_lines.push((
                format!(
                    "  limits {}/file · {} total · {} mods · {} guest",
                    budget(resources.module_bytes),
                    budget(resources.total_module_bytes),
                    resources.module_count,
                    budget(resources.memory_bytes)
                ),
                false,
            ));
            body_lines.push((String::new(), false));
            if file.availability == HemAvailability::Rebuilt {
                for line in [
                    "It was built for this system. A process of its own loads it",
                    "with your rights and does not contain it: it can read and",
                    "change your files and start programs. Its edits to this",
                    "document and its names still wait for your review.",
                ] {
                    body_lines.push((line.into(), false));
                }
            } else {
                #[cfg(windows)]
                body_lines.extend([
                    (
                        "It is native code. The helper process loads it with your".into(),
                        false,
                    ),
                    (
                        "rights and does not contain it: it can read and change your".into(),
                        false,
                    ),
                    (
                        "files and start programs. Its edits to this document and its".into(),
                        false,
                    ),
                ]);
                #[cfg(not(windows))]
                {
                    body_lines.push((format!("Status: {}", file.availability.row_label()), false));
                    match &file.availability {
                        HemAvailability::Qualified(artifact) => body_lines.push((
                            format!(
                                "Exact {} artifact; recorded scenarios retain evidence.",
                                artifact.name()
                            ),
                            false,
                        )),
                        HemAvailability::BestEffort => body_lines.push((
                            "No parity or support claim for this artifact or scenario.".into(),
                            false,
                        )),
                        HemAvailability::Rebuilt => {}
                        HemAvailability::Unavailable(reason) => {
                            body_lines.push((format!("Unavailable: {reason}"), false))
                        }
                    }
                    body_lines.extend([
                        (
                            "A separate interpreter applies the same bounded, restricted".into(),
                            false,
                        ),
                        (
                            "policy in either case. A failure stops that helper. Its".into(),
                            false,
                        ),
                        (
                            "edits to this document and its names wait for your review.".into(),
                            false,
                        ),
                    ]);
                }
                #[cfg(windows)]
                body_lines.push(("names still wait for your review.".into(), false));
                // The same DEP states as F6 Info. Before the load this follows
                // the module's mark; Info shows what the helper then reported.
                #[cfg(windows)]
                {
                    let dep = if *without_dep {
                        wire::Dep::DisabledForCompatibility
                    } else {
                        wire::Dep::Enabled
                    };
                    body_lines.push((format!("DEP for this load: {}", dep.label()), false));
                }
                #[cfg(not(windows))]
                {
                    let _ = without_dep;
                    body_lines.push((
                        format!(
                            "DEP: {}; no DEP-equivalent protection.",
                            wire::Dep::NotApplicable.label()
                        ),
                        false,
                    ));
                }
            }
            if *purpose == Purpose::Info {
                // Registration is the module's own code, so Info asks too.
                body_lines.push((
                    "Info runs its load and registration code, not its entry point.".into(),
                    false,
                ));
            }
            "HEM module".to_owned()
        }
        #[cfg(windows)]
        // Native HEM load code owns HIEW's console while it registers.
        HemDialog::Starting { .. } => return,
        #[cfg(not(windows))]
        HemDialog::Starting {
            file,
            purpose,
            started,
            stage,
            ..
        } => {
            let lines = vec![
                Line::raw(match purpose {
                    Purpose::Run => format!("Loading {}", file.file),
                    Purpose::Info => format!("Loading {} to retrieve metadata", file.file),
                }),
                Line::raw(stage.as_str()),
                Line::raw(format!("Elapsed: {} seconds", started.elapsed().as_secs())),
            ];
            render_progress(frame, area, lines, true);
            return;
        }
        // The screen is the module's, as in HIEW; only its wait message shows.
        HemDialog::Running(run) if run.lends_console() => {
            let Some(waiting) = &run.waiting else {
                return;
            };
            body_lines.push((escaped_text(waiting), false));
            run.name.clone()
        }
        HemDialog::Running(run) => match &run.asking {
            None => {
                let mut lines = vec![
                    Line::raw(format!("{} is running", run.name)),
                    Line::raw(format!("for {} seconds", run.started.elapsed().as_secs())),
                ];
                if let Some(waiting) = &run.waiting {
                    lines.push(Line::raw(escaped_text(waiting)));
                }
                // Only a stop request takes the screen from a working module.
                lines.push(Line::raw(
                    "Esc again stops the module; its writes are discarded.",
                ));
                render_progress(frame, area, lines, true);
                return;
            }
            Some(Asking::Message { .. }) => return,
            Some(Asking::Window { .. } | Asking::Menu { .. }) => return,
            Some(Asking::Text {
                title, field: text, ..
            }) => {
                body_lines.push((String::new(), false));
                field = Some(text);
                title.clone()
            }
            Some(Asking::Peer {
                short_name,
                file,
                sha256,
            }) => {
                body_lines.push((
                    format!(
                        "{} asks for the module \"{}\".",
                        run.name,
                        escaped_text(short_name)
                    ),
                    false,
                ));
                body_lines.push((format!("Load {} as a peer?", file.file), false));
                body_lines.push(("  SHA-256".into(), false));
                body_lines.push((format!("  {sha256}"), false));
                body_lines.push((String::new(), false));
                #[cfg(windows)]
                body_lines.push((
                    "It is native code too: it runs with your rights,".into(),
                    false,
                ));
                #[cfg(windows)]
                body_lines.push(("in the same helper, until the module ends.".into(), false));
                #[cfg(not(windows))]
                body_lines.extend([
                    (
                        "It runs beside the first module in the restricted helper,".into(),
                        false,
                    ),
                    ("until that first module ends.".into(), false),
                ]);
                "HEM peer".to_owned()
            }
            Some(Asking::Dual {
                title,
                hex,
                field: text,
                ..
            }) => {
                body_lines.push((String::new(), false));
                field = Some(text);
                format!("{title} ({})", if *hex { "hex" } else { "text" })
            }
        },
        HemDialog::Review(review) => {
            let outcome = format!("{}: {}", review.name, review.outcome);
            body_lines.extend(
                wrapped_rows(&outcome, text_columns)
                    .into_iter()
                    .map(|row| (row, false)),
            );
            if let Some(edit) = &review.proposal {
                body_lines.push((format!("Proposed edit: {}", edit.summary()), false));
            }
            let names = review.labels.iter().filter(|label| !label.comment).count();
            let comments = review.labels.len() - names;
            if review.has_results() {
                let state = match (review.marked, review.kept) {
                    (_, true) => " (kept)",
                    (true, false) => " (shown)",
                    (false, false) => "",
                };
                body_lines.push((
                    format!(
                        "{names} names, {comments} comments, {} colored ranges{state}",
                        review.colors.len()
                    ),
                    false,
                ));
            }
            for note in review.notes.iter().take(REVIEW_NOTES) {
                let note = format!("Note: {}", escaped_text(note));
                body_lines.extend(
                    wrapped_rows(&note, text_columns)
                        .into_iter()
                        .map(|row| (row, false)),
                );
            }
            if review.notes.len() > REVIEW_NOTES {
                body_lines.push((
                    format!("and {} more notes", review.notes.len() - REVIEW_NOTES),
                    false,
                ));
            }
            if let Some(error) = &review.error {
                body_lines.extend(
                    wrapped_rows(&escaped_text(error), text_columns)
                        .into_iter()
                        .map(|row| (row, false)),
                );
            }
            if review.reread {
                body_lines.push(("Closing this reads the file again.".into(), false));
            }
            "HEM module".to_owned()
        }
    };
    let height = (body_lines.len() as u16).saturating_add(5).min(area.height);
    let surface = dialog_surface_layout(
        frame,
        area,
        DIALOG_COLUMNS,
        height,
        Line::from(format!(" {} ", escaped_text(&title))).centered(),
        PANEL,
    );
    let body = surface.content.inner(Margin::new(1, 0));
    for (index, (text, selected)) in body_lines.iter().enumerate() {
        let style = if *selected { FOCUSED_ROW } else { PANEL };
        frame.render_widget(
            Paragraph::new(text.as_str()).style(style),
            row(body, index as u16),
        );
    }
    if let Some(field) = field {
        field.render(frame, row(body, 0), true, false);
    }
    if let Some(error) = error {
        frame.render_widget(
            Paragraph::new(escaped_text(error)).style(PANEL),
            row(body, body.height.saturating_sub(1)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::annotations::{AnnotationValue, MarkColor};
    use hiewbie_core::{Document, Editor, FileOffset, MemorySource};
    use hiewbie_hem::abi::KeyRow;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn review_rows_wrap_at_spaces_cut_long_words_and_stay_bounded() {
        let reason = "PE CheckSum Adjuster: Stopped: CheckSumAdjust.hem tried to change \
                      a read-only file; the change was refused";
        assert_eq!(
            wrapped_rows(reason, 68),
            [
                "PE CheckSum Adjuster: Stopped: CheckSumAdjust.hem tried to change a",
                "read-only file; the change was refused",
            ]
        );
        assert_eq!(wrapped_rows("Completed", 68), ["Completed"]);
        assert_eq!(wrapped_rows("", 68), [""]);
        assert_eq!(wrapped_rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrapped_rows("界界界", 4), ["界界", "界"]);
        let long = "word ".repeat(10_000);
        let rows = wrapped_rows(&long, 12);
        assert_eq!(rows.len(), WRAPPED_ROWS);
        assert_eq!(rows[2], "word word...");
        assert!(
            rows.iter()
                .all(|row| ratatui::text::Span::raw(row.as_str()).width() <= 12)
        );
    }

    #[test]
    fn queued_module_input_cannot_discard_a_draft() {
        let document = Document::new(MemorySource::new(vec![0]));
        let mut ui = Ui::new(Editor::new(document, false), "fixture.bin".into());
        ui.hem.console_input.push_back(KeyRecord {
            pressed: true,
            virtual_key: 0x4e,
            ..KeyRecord::default()
        });
        ui.save_display = Some(super::super::SaveDisplay::Unfinished(Box::new(
            super::super::unfinished::Review::draft(None, Vec::new()),
        )));
        assert!(ui.prepare_recovery_review(&mut Default::default(), &mut Default::default()));
        assert_eq!(ui.take_hem_console_key(), None);
    }

    #[test]
    fn portable_console_keys_wait_for_dialog_and_keep_order() {
        let document = Document::new(MemorySource::new(vec![0]));
        let mut ui = Ui::new(Editor::new(document, false), "fixture.bin".into());
        let first = KeyRecord {
            pressed: true,
            virtual_key: 0x08,
            ..KeyRecord::default()
        };
        let second = KeyRecord {
            pressed: false,
            virtual_key: 0x08,
            ..KeyRecord::default()
        };
        ui.hem.console_input.extend([first, second]);
        ui.dialog = Some(super::super::Dialog::Calculator);
        assert_eq!(ui.take_hem_console_key(), None);
        ui.dialog = None;
        assert_eq!(ui.take_hem_console_key(), Some(first));
        assert_eq!(ui.take_hem_console_key(), Some(second));
        assert_eq!(ui.take_hem_console_key(), None);
    }

    #[test]
    fn module_message_shows_original_choices_on_a_red_surface() {
        let mut message = Asking::new(Request::Message {
            title: String::new(),
            text: "Do set entrypoint here ? [y/n]".into(),
        })
        .unwrap();
        assert_eq!(message_title("", "PE EP Here"), "PE EP Here");
        assert_eq!(
            message
                .key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE))
                .unwrap(),
            Some(Reply::Status(i32::from(b'Y')))
        );
        assert_eq!(
            message
                .key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE))
                .unwrap(),
            Some(Reply::Status(i32::from(b'N')))
        );

        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget(Paragraph::new("status"), Rect::new(0, 0, 80, 1));
                frame.render_widget(Paragraph::new("functions"), Rect::new(0, 24, 80, 1));
                render_message(
                    frame,
                    frame.area(),
                    message_title("", "PE EP Here"),
                    "Do set entrypoint here ? [y/n]",
                    None,
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row_text = |y| {
            (0..80)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect::<String>()
        };
        assert_eq!(buffer[(0, 0)].symbol(), "s");
        assert_eq!(buffer[(0, 24)].symbol(), "f");
        assert!((1..24).any(|y| row_text(y).contains("PE EP Here")));
        let prompt_row = (1..24)
            .find(|&y| row_text(y).contains("Do set entrypoint here ? [y/n]"))
            .expect("the module choices are visible");
        let prompt_column = row_text(prompt_row).find("Do set entrypoint").unwrap();
        assert_eq!(buffer[(prompt_column as u16, prompt_row)].bg, Color::Red);
        assert_eq!(buffer[(20, prompt_row)].bg, Color::Red);
        assert_ne!(buffer[(10, prompt_row)].bg, Color::Red);
        assert_ne!(buffer[(70, prompt_row)].bg, Color::Red);
        assert!(!(1..24).any(|y| row_text(y).contains("Enter | Esc")));
    }

    #[test]
    fn module_function_bar_shows_hashes_copy_actions() {
        let mut row = KeyRow::default();
        row.keys[4] = (true, "Copy".into());
        row.keys[5] = (true, "CpyAll".into());
        let keys = [Some(row), None, None, None];
        let named = named_module_keys(&keys);
        assert_eq!(named.len(), 2);
        assert_eq!(
            named[0].key,
            KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE)
        );
        assert_eq!(
            named[1].key,
            KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE)
        );

        let mut terminal = Terminal::new(TestBackend::new(120, 25)).unwrap();
        terminal
            .draw(|frame| {
                super::super::modal_keys::render_named(
                    frame,
                    Rect::new(0, 24, 120, 1),
                    &[] as &[super::super::modal_keys::Binding<()>],
                    &named,
                    super::super::modal_keys::Bar::TwelveSlots,
                    KeyModifiers::NONE,
                );
            })
            .unwrap();
        let footer = (0..120)
            .map(|column| {
                terminal.backend().buffer()[(column, 24)]
                    .symbol()
                    .to_owned()
            })
            .collect::<String>();
        assert!(footer.contains("5Copy"), "{footer}");
        assert!(footer.contains("6CpyAll"), "{footer}");
    }

    #[test]
    fn menu_keeps_the_module_width_and_centers_the_selected_choice() {
        let lines: Vec<String> = (0..133).map(|index| format!("Parser {index:03}")).collect();
        let asking = Asking::new(Request::Menu {
            title: "Select Parser".into(),
            lines: lines.clone(),
            width: 25,
            start: 69,
            keys: Box::new(Keys::default()),
        })
        .unwrap();
        assert!(matches!(
            asking,
            Asking::Menu {
                width: 25,
                selected: 68,
                ..
            }
        ));
        let (first, shown) = menu_window(&lines, 68, MENU_LINES);
        assert_eq!(first, 57);
        assert_eq!(shown.len(), 22);

        let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
        terminal
            .draw(|frame| render_menu(frame, frame.area(), "Select Parser", &lines, 25, 68, None))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(24, 2)].bg, Color::Cyan);
        assert_eq!(buffer[(28, 4)].symbol(), "P");
        assert_eq!(buffer[(28, 4)].fg, Color::Blue);
        assert_eq!(buffer[(28, 15)].symbol(), "P");
        assert_eq!(buffer[(28, 15)].fg, Color::White);
        assert_eq!(buffer[(28, 15)].bg, Color::Black);
        assert!(
            (0..80)
                .map(|x| buffer[(x, 3)].symbol())
                .collect::<String>()
                .contains("Select Parser")
        );
    }

    #[test]
    fn menu_respects_status_and_function_rows_at_80_by_25() {
        let lines: Vec<String> = (0..133).map(|index| format!("Parser {index:03}")).collect();
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        terminal
            .draw(|frame| render_menu(frame, frame.area(), "Select Parser", &lines, 25, 68, None))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(24, 2)].bg, Color::Cyan);
        assert_eq!(buffer[(24, 22)].bg, Color::Cyan);
        assert_ne!(buffer[(24, 1)].bg, Color::Cyan);
        assert_ne!(buffer[(24, 23)].bg, Color::Cyan);
    }

    /// Replays every key of the licensed HIEW 8.63 runs in
    /// `docs/evidence/hem/window-scroll-hiew-863.json` and expects the same
    /// first visible and current lines after each one.
    #[test]
    fn window_keys_move_like_hiew_8_63() {
        let record: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../docs/evidence/hem/window-scroll-hiew-863.json"
        ))
        .unwrap();
        let runs = record["runs"].as_array().unwrap();
        assert_eq!(runs.len(), 3);
        for run in runs {
            let lines = run["lines"].as_u64().unwrap() as usize;
            let page = run["visible"].as_u64().unwrap() as usize;
            let number =
                |step: &serde_json::Value, field: &str| step[field].as_u64().unwrap() as usize;
            let mut scroll = ListScroll::default();
            let steps = run["steps"].as_array().unwrap();
            assert_eq!(steps[0]["key"], "Enter");
            assert_eq!((scroll.current, scroll.fit(page, lines)), (0, 0));
            for (index, step) in steps.iter().enumerate().skip(1) {
                let code = match step["key"].as_str().unwrap() {
                    "Down" => KeyCode::Down,
                    "Up" => KeyCode::Up,
                    "PageDown" => KeyCode::PageDown,
                    "PageUp" => KeyCode::PageUp,
                    "Home" => KeyCode::Home,
                    "End" => KeyCode::End,
                    "Left" => KeyCode::Left,
                    "Right" => KeyCode::Right,
                    "Escape" => {
                        assert_eq!(step["window"], "closed");
                        continue;
                    }
                    other => panic!("no key {other}"),
                };
                scroll.key(code, lines);
                assert_eq!(
                    (scroll.current, scroll.fit(page, lines)),
                    (number(step, "current"), number(step, "top")),
                    "{} at {}x{}, step {index} ({code:?})",
                    run["input"],
                    run["columns"],
                    run["rows"]
                );
            }
        }
        // A window that fits does not scroll, and Left and Right do nothing.
        let mut scroll = ListScroll::default();
        assert_eq!(scroll.fit(17, 5), 0);
        for (code, current) in [(KeyCode::PageDown, 4), (KeyCode::Up, 3), (KeyCode::Home, 0)] {
            scroll.key(code, 5);
            assert_eq!((scroll.current, scroll.fit(17, 5)), (current, 0));
        }
        assert!(!scroll.key(KeyCode::Left, 5));
        assert!(!scroll.key(KeyCode::Right, 5));
    }

    #[test]
    fn window_scrolls_to_its_last_line_and_back_at_80_by_25() {
        let mut lines: Vec<String> = (0..28).map(|index| format!(" line {index:02}")).collect();
        lines[5] = format!(" wide {}", "x".repeat(70));
        let mut row = KeyRow::default();
        row.keys[1] = (true, "Copy".into());
        let mut asking = Asking::new(Request::Window {
            title: " Fixture window ".into(),
            lines,
            width: 0,
            keys: Box::new([Some(row), None, None, None]),
        })
        .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(80, 25)).unwrap();
        let mut draw = |asking: &Asking| {
            let Asking::Window {
                title,
                lines,
                width,
                scroll,
                ..
            } = asking
            else {
                unreachable!()
            };
            terminal
                .draw(|frame| {
                    render_window(frame, frame.area(), title, lines, *width, scroll, None)
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            let text = |y: u16| {
                (0..80)
                    .map(|x| buffer[(x, y)].symbol().to_owned())
                    .collect::<String>()
            };
            let rows: Vec<String> = (4..21).map(text).collect();
            let current: Vec<u16> = (4..21)
                .filter(|&y| buffer[(8, y)].fg == Color::White)
                .map(|y| y - 4)
                .collect();
            (text(3), text(2), rows, current, buffer)
        };
        let press = |asking: &mut Asking, code: KeyCode| {
            asking.key(KeyEvent::new(code, KeyModifiers::NONE)).unwrap()
        };

        // HIEW 8.63 at 80×25: a gray panel at columns 4-75 and rows 2-22, the
        // frame at 6-73, 17 lines and the first one current.
        let (frame_top, close_row, rows, current, buffer) = draw(&asking);
        assert!(frame_top.contains("╔") && frame_top.contains(" Fixture window "));
        assert_eq!(buffer[(6, 3)].symbol(), "╔");
        assert_eq!(buffer[(73, 3)].symbol(), "╗");
        assert_eq!(&close_row[73..76], "[x]");
        assert_eq!(
            (buffer[(4, 2)].bg, buffer[(75, 22)].bg),
            (Color::Gray, Color::Gray)
        );
        assert!(rows[0].contains("line 00") && rows[16].contains("line 16"));
        assert_eq!(buffer[(72, 9)].symbol(), CLIPPED);
        assert_eq!(current, [0]);

        for _ in 0..17 {
            assert_eq!(press(&mut asking, KeyCode::Down), None);
        }
        let (_, _, rows, current, _) = draw(&asking);
        assert!(rows[0].contains("line 01") && rows[16].contains("line 17"));
        assert_eq!(current, [16]);
        assert_eq!(press(&mut asking, KeyCode::PageDown), None);
        let (_, _, rows, current, _) = draw(&asking);
        assert!(rows[16].contains("line 27"));
        assert_eq!(current, [16]);
        assert_eq!(press(&mut asking, KeyCode::Home), None);
        assert_eq!(press(&mut asking, KeyCode::End), None);
        let (_, _, rows, current, _) = draw(&asking);
        assert!(rows[0].contains("line 11") && rows[16].contains("line 27"));
        assert_eq!(current, [16]);
        for _ in 0..17 {
            assert_eq!(press(&mut asking, KeyCode::Up), None);
        }
        let (_, _, rows, current, _) = draw(&asking);
        assert!(rows[0].contains("line 10"));
        assert_eq!(current, [0]);
        assert_eq!(press(&mut asking, KeyCode::PageUp), None);
        let (_, _, rows, current, _) = draw(&asking);
        assert!(rows[0].contains("line 00"));
        assert_eq!(current, [0]);
        assert_eq!(press(&mut asking, KeyCode::End), None);
        assert_eq!(press(&mut asking, KeyCode::Home), None);
        let (_, _, rows, current, _) = draw(&asking);
        assert!(rows[0].contains("line 00"));
        assert_eq!(current, [0]);

        // The module's keys still go to the module, and Esc closes the window.
        assert_eq!(
            press(&mut asking, KeyCode::F(2)),
            Some(Reply::Choice {
                status: status::OK,
                key: abi::function_key(Modifiers::None, 2).unwrap(),
            })
        );
        assert_eq!(
            press(&mut asking, KeyCode::Esc),
            Some(Reply::Choice {
                status: status::OK,
                key: 0,
            })
        );
    }

    fn review(editor: &Editor<MemorySource>) -> HemReview {
        let label = |offset, comment, text: &str| Label {
            offset,
            local: None,
            comment,
            text: text.into(),
        };
        HemReview {
            name: "fixture.hem".into(),
            owner: owner("Fixture"),
            revision: editor.document().revision().ok(),
            outcome: "Completed".into(),
            proposal: None,
            labels: vec![
                label(0x40, false, "fixture name"),
                label(0x41, true, "fixture comment"),
            ],
            colors: vec![Colored {
                offset: 0x40,
                length: 4,
                attribute: 0x9F,
                color: MarkColor::Cyan,
            }],
            notes: Vec::new(),
            marked: false,
            kept: false,
            error: None,
            reread: false,
        }
    }

    #[test]
    fn colors_of_a_module_show_at_once_and_f4_keeps_them_with_its_names() {
        let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 0x100])), false);
        let at = FileOffset::new;
        let mut review = review(&editor);
        mark_results(&mut review, &mut editor);
        assert!(review.marked);
        assert_eq!(review.error, None);
        // The color covers its whole range, the named bytes too, and the name
        // describes only its own byte.
        for offset in 0x40..0x44 {
            assert_eq!(editor.extension_color(at(offset)), Some(MarkColor::Cyan));
            assert!(editor.extension_mark(at(offset)));
        }
        assert_eq!(editor.extension_color(at(0x44)), None);
        assert_eq!(
            editor.extension_label(at(0x40)),
            Some(("hem:Fixture", "fixture name"))
        );
        assert_eq!(editor.extension_label(at(0x42)), None);
        assert_eq!(editor.annotation_color(at(0x40)), None);

        // A color of the user's own shows over the module's once it is kept.
        editor.dispatch(Command::GotoFileTarget(at(0x42))).unwrap();
        editor
            .dispatch(Command::SetAnnotationColor(MarkColor::Green.into()))
            .unwrap();
        assert!(keep_results(&mut review, &mut editor));
        assert!(review.kept);
        assert_eq!(
            review.error.as_deref(),
            Some("Added 1 name, 1 comment and 1 colored range")
        );
        let owned: Vec<_> = editor
            .annotations()
            .entries()
            .iter()
            .filter(|entry| entry.owner.is_some())
            .map(|entry| {
                let anchor = entry.anchor;
                (
                    anchor.offset.expect("file-backed fixture"),
                    anchor.length,
                    entry.value.clone(),
                )
            })
            .collect();
        assert_eq!(
            owned,
            [
                (0x40, 1, AnnotationValue::Name("fixture name".into())),
                (0x41, 1, AnnotationValue::Comment("fixture comment".into())),
                (0x40, 4, AnnotationValue::Color(MarkColor::Cyan.into())),
            ]
        );
        assert!(editor.annotations().validate());
        let colors: Vec<_> = (0x40..0x45)
            .map(|offset| editor.annotation_color(at(offset)))
            .collect();
        let (cyan, green) = (Some(MarkColor::Cyan.into()), Some(MarkColor::Green.into()));
        assert_eq!(colors, [cyan, cyan, green, cyan, None]);

        // F3 takes the marks away; what F4 kept stays until F4 again.
        editor.clear_extension_marks(Some(&review.owner));
        assert!(!editor.extension_mark(at(0x40)));
        assert_eq!(editor.annotation_color(at(0x41)), cyan);
        assert!(keep_results(&mut review, &mut editor));
        assert!(!review.kept);
        assert_eq!(
            review.error.as_deref(),
            Some("Removed 1 name, 1 comment and 1 colored range")
        );
        assert_eq!(editor.annotations().entries().len(), 1);
        assert_eq!(editor.annotation_color(at(0x41)), None);
        assert_eq!(editor.annotation_color(at(0x42)), green);
    }

    #[test]
    fn an_owner_is_the_short_name_in_the_characters_annotations_accept() {
        assert_eq!(owner("Xor block"), "hem:Xor block");
        assert_eq!(owner(""), "hem:_");
        assert_eq!(owner("tab\there"), "hem:tab_here");
        assert_eq!(owner("a name of twenty chars"), "hem:a name of twent");
    }

    #[test]
    fn the_review_says_what_a_console_hook_does_here() {
        let output = wire::HOOK_WRITE_OUTPUT_W;
        assert_eq!(
            hook_note(output, true, true),
            "it replaced WriteConsoleOutputW in the imports of the program, as in HIEW: it stays loaded until the editor exits, and every screen passes through it"
        );
        // KBD_CYR's hook.
        assert_eq!(
            hook_note(wire::HOOK_READ_INPUT_A, true, true),
            "it replaced ReadConsoleInputA in the imports of the program, as in HIEW: it stays loaded until the editor exits, and every key passes through it"
        );
        assert!(
            hook_note(output | wire::HOOK_READ_INPUT_A, true, true)
                .ends_with("every screen and every key pass through it")
        );
        // HIEW reads keys with ReadConsoleInputA only.
        let wide_input = 1 << 1;
        assert_eq!(
            hook_note(wide_input, false, true),
            "it replaced ReadConsoleInputW in the imports of the program; neither HIEW nor the editor calls ReadConsoleInputW, so it was unloaded"
        );
        assert!(hook_note(output | wide_input, true, true).ends_with(
            "every screen passes through it; neither HIEW nor the editor calls ReadConsoleInputW"
        ));
        assert_eq!(
            hook_note(output, false, false),
            "it replaced WriteConsoleOutputW in the imports of the program"
        );
        // Eight modules already stay loaded: a separate note says so.
        assert_eq!(
            hook_note(output, false, true),
            "it replaced WriteConsoleOutputW in the imports of the program"
        );
    }
}
