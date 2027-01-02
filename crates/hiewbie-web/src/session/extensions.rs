//! WebAssembly analysis extensions in the browser. The worker has no second
//! thread, so an analysis runs one fuel slice per step request and Escape
//! reaches the worker between steps. The plugin runtime, limits, report
//! validation, and edit consent are the same as in the native editor.

use std::collections::BTreeMap;
use std::time::Duration;

use hiewbie_core::annotations::MarkColor;
use hiewbie_core::extensions::{
    ActionKey, AnalysisManifest, Artifact, CommandPlacement, Decision, Descriptor, Entry, Input,
    Permission, ProposedEdit, ResidentView, ResidentViewKind, RowCommand, SavedDecision,
};
use hiewbie_core::formats::FileRange;
use hiewbie_core::instructions::{
    ContributedArchitecture, ContributedName, MAX_DECODER_CONFIG_BYTES,
};
use hiewbie_core::{
    ByteSource, Command, DocumentRevision, Error, ExtensionFindingActions, FileOffset, ViewMode,
};
use hiewbie_plugin::{
    Analysis, ContextSnapshot, Finding, FollowStep, Follower, Given, MAX_STATE_BYTES, News, Plugin,
    Report, RowEffect, RowStyle, StartError, Started, ViewEvent, ViewKey, ViewRow, ViewSize, abi2,
    context as plugin_context, context_events, field_at, field_row,
};
use serde::Serialize;

use super::extension_requests::{ExtensionRequestFrame, Requests};
use super::{DecoderFileFrame, Session};
use crate::command_catalog::{Support, support};

mod pixels;
mod screens;
pub(super) use pixels::PixelFrame;
pub(super) use screens::{KeptScreen, ScreenEvent, ScreenFrame, ScreenPanel};

/// The clock of a decoder batch's deadline: the worker's in the browser.
#[cfg(target_arch = "wasm32")]
fn decoder_clock() -> Duration {
    crate::abi::monotonic()
}

#[cfg(not(target_arch = "wasm32"))]
fn decoder_clock() -> Duration {
    hiewbie_plugin::monotonic()
}

pub(super) struct LoadedPlugin {
    id: String,
    plugin: Plugin,
    /// What the user entered for the last run.
    arguments: Option<Vec<String>>,
    /// The files the user chose, by argument.
    files: BTreeMap<usize, Vec<u8>>,
}

pub(super) struct ExtensionRun {
    pub(super) ticket: u32,
    pub(super) manifest: AnalysisManifest,
    /// The document state a module with `input=document` may read.
    revision: DocumentRevision,
    /// What the analysis starts from. An event of an open view has none: its
    /// report replaces the view of the open results.
    source: Option<RunSource>,
    resident: Option<ResidentRun>,
    /// The call belongs to the open screen of a format view.
    screen: bool,
    pub(super) analysis: Analysis,
    pub(super) requests: Requests,
}

struct ResidentRun {
    view: ResidentView,
    context: ContextSnapshot,
    opening: bool,
}

struct RunSource {
    base: FileOffset,
    /// The bytes the guest received, kept to bind a proposed edit.
    input: Vec<u8>,
}

pub(super) struct ResidentExtension {
    manifest: AnalysisManifest,
    view: ResidentView,
    ticket: u32,
    revision: DocumentRevision,
    base: FileOffset,
    context: ContextSnapshot,
    report: Report,
    guest: Option<Analysis>,
    selected: usize,
    column: usize,
    focused: bool,
    stopped: Option<String>,
    /// The cell cursor and the proposal state of a pixels view.
    pixels: Option<pixels::PixelState>,
}

pub(super) struct ExtensionResults {
    return_row: Option<usize>,
    ticket: u32,
    manifest: AnalysisManifest,
    message: Option<String>,
    base: FileOffset,
    /// The revision the findings describe.
    revision: DocumentRevision,
    findings: Vec<Finding>,
    /// Rows of the module's own view.
    view: Vec<ViewRow>,
    /// Bytes the extension proposes, until the user applies or discards them.
    proposal: Option<ProposedEdit>,
    /// Data derived from the input, for the page to offer as a download.
    derived: Option<Vec<u8>>,
    /// The guest behind an interactive view, between its events.
    guest: Option<Analysis>,
    /// The keys of the manifest that do nothing in this view, and why.
    unavailable: Vec<(ActionKey, String)>,
    /// The analysis still runs, and this is what it showed early.
    live: bool,
    /// How many reports the run has shown before this one.
    earlier: u32,
    /// Why the last request of the module had no answer.
    problem: Option<String>,
    /// The reply to a key of a pixels view proposed the bytes under review.
    cells: bool,
}

impl ExtensionResults {
    fn unavailable(&self, key: ActionKey) -> Option<&str> {
        let mut unavailable = self.unavailable.iter();
        unavailable
            .find(|(other, _)| *other == key)
            .map(|(_, reason)| reason.as_str())
    }

    /// `arguments` are the values of the manifest, with what the user entered.
    fn actions(&self, arguments: &[ExtensionArgumentFrame]) -> Vec<ExtensionActionFrame> {
        if self.guest.is_none() {
            return Vec::new();
        }
        let actions = self.manifest.actions.iter();
        actions
            .map(|action| {
                let reason = self.unavailable(action.key);
                ExtensionActionFrame {
                    key: action.key.to_string(),
                    label: action.label.clone(),
                    description: reason.unwrap_or(&action.description).to_owned(),
                    available: reason.is_none(),
                    asks: action.asks.and_then(|index| arguments.get(index).cloned()),
                }
            })
            .collect()
    }

    /// What an analysis showed early, after the host ended it.
    fn incomplete(mut self) -> Self {
        let report = Report {
            message: self.message.take(),
            ..Report::default()
        };
        self.message = report.incomplete().message;
        self.live = false;
        self
    }
}

/// Shown after an event the guest did not answer.
const VIEW_STOPPED: &str = "the view no longer takes keys";

/// Bytes of the first change shown before consent, as in the native editor.
const PREVIEW_BYTES: usize = 8;

#[derive(Serialize, Debug)]
pub(super) struct ExtensionEntryFrame {
    pub(super) name: String,
    /// Empty for an operation.
    pub(super) version: String,
    pub(super) description: String,
    /// The entry needs a finished block in Hex or Decode.
    pub(super) block: bool,
    /// What a session or saved decision is about, if there is one; Forget
    /// removes it.
    pub(super) decided: Option<String>,
    /// Whether the entry follows the cursor; `None` when it cannot.
    pub(super) follows: Option<bool>,
    /// The ID the page stores private data under, if the module keeps any.
    pub(super) storage: Option<String>,
    /// What F1 says about the entry.
    pub(super) help: Vec<String>,
    /// The values to enter before a run.
    pub(super) arguments: Vec<ExtensionArgumentFrame>,
}

/// A schema 4 extension command contributed to the browser command index.
/// Its owner remains the extension catalog row so the existing argument and
/// result workflows can be reused without a second plugin UI.
#[derive(Serialize, Debug)]
pub(super) struct ExtensionCommandFrame {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) extension: usize,
    pub(super) arguments: Vec<ExtensionCommandArgumentFrame>,
    /// Optional terminal-independent chord suggested by the manifest. A
    /// frontend binds it only when its own commands and other plugins do not
    /// already own that chord.
    pub(super) shortcut: Option<String>,
    /// Show the command in the ordinary browser application menu.
    pub(super) main: bool,
    /// Show the command in the byte/instruction context menu.
    pub(super) context: bool,
    /// The user enters values before the command runs.
    pub(super) asks: bool,
    /// Present when the current snapshot or the implemented ABI cannot run
    /// the command. Dispatch recomputes this value before starting the guest.
    pub(super) unavailable: Option<String>,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionCommandArgumentFrame {
    pub(super) name: String,
    pub(super) kind: &'static str,
    pub(super) required: bool,
    pub(super) choices: Vec<String>,
}

#[derive(Clone, Serialize, Debug)]
pub(super) struct ExtensionArgumentFrame {
    pub(super) label: String,
    /// The user chooses a file of at most this many bytes instead of typing.
    pub(super) file_limit: Option<usize>,
    pub(super) hint: &'static str,
    /// The user chooses one of these instead of typing.
    pub(super) choices: Vec<String>,
    /// What the user entered last, or the default of the manifest.
    pub(super) text: String,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionDataFrame {
    pub(super) id: String,
    /// Hexadecimal; empty removes the data.
    pub(super) data: String,
}

fn hex_text(bytes: &[u8]) -> String {
    use std::fmt::Write;

    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// How long a decision about an edit proposal or a request lasts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DecisionScope {
    /// This proposal or request only.
    Once,
    /// Until the page reloads.
    Session,
    /// Until the user forgets it; the page stores it.
    Saved,
}

pub(super) fn decision_scope(session: bool, save: bool) -> DecisionScope {
    match (session, save) {
        (_, true) => DecisionScope::Saved,
        (true, false) => DecisionScope::Session,
        (false, false) => DecisionScope::Once,
    }
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionRunFrame {
    /// `scanning` while the worker steps the module, `asking` while a request
    /// needs a decision of the user, `sending` while the worker sends it, and
    /// `receiving` while the module waits for more of the answer.
    pub(super) state: &'static str,
    pub(super) ticket: u32,
    pub(super) name: String,
    pub(super) request: Option<ExtensionRequestFrame>,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionResultsFrame {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) selected: Option<usize>,
    pub(super) ticket: u32,
    pub(super) name: String,
    pub(super) summary: String,
    pub(super) rows: Vec<ExtensionFindingFrame>,
    /// Rows of the module's own view; the panel opens on them when present.
    pub(super) view: Vec<ExtensionViewFrame>,
    /// The view takes keys; see `extension_view_event`.
    pub(super) interactive: bool,
    pub(super) directory: bool,
    /// The function keys that the view has, when it takes keys.
    pub(super) actions: Vec<ExtensionActionFrame>,
    /// The module wants the size of the view; see `extension_view_size`.
    pub(super) sized: bool,
    pub(super) proposal: Option<ExtensionProposalFrame>,
    /// The findings are marked in the views.
    pub(super) marked: bool,
    /// Findings from an earlier run of this extension are kept in Names.
    pub(super) kept: bool,
    /// F3 can mark findings or clear this extension's earlier marks.
    pub(super) mark_available: bool,
    /// F4 can keep findings or remove this extension's earlier annotations.
    pub(super) keep_available: bool,
    /// Data the page can fetch with `hx_extension_output`.
    pub(super) output: Option<ExtensionOutputFrame>,
    /// The analysis still runs, and these are its results so far.
    pub(super) live: bool,
    /// How many reports the run has shown before this one.
    pub(super) earlier: u32,
    pub(super) problem: Option<String>,
}

#[derive(Serialize, Debug)]
pub(super) struct ResidentExtensionFrame {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) kind: &'static str,
    pub(super) summary: String,
    pub(super) view: Vec<ExtensionViewFrame>,
    pub(super) selected: usize,
    pub(super) column: usize,
    pub(super) focused: bool,
    pub(super) stopped: Option<String>,
    /// The grid of a pixels view, which the page draws instead of rows.
    pub(super) pixels: Option<PixelFrame>,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionActionFrame {
    /// Such as `F5` or `Shift+F5`, for `extension_view_event`.
    pub(super) key: String,
    pub(super) label: String,
    /// What it does, or why it does nothing now.
    pub(super) description: String,
    pub(super) available: bool,
    /// The value to enter first, for `extension_view_value`.
    pub(super) asks: Option<ExtensionArgumentFrame>,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionOutputFrame {
    /// `text` or `bytes`.
    pub(super) kind: &'static str,
    pub(super) length: usize,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionProposalFrame {
    /// Changed bytes, ranges and span.
    pub(super) changes: String,
    /// What happens to the bytes after the change, when they move.
    pub(super) movement: Option<String>,
    /// The first change, before and after.
    pub(super) preview: String,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionViewFrame {
    /// The file offset the row goes to, if it has one.
    pub(super) offset: Option<String>,
    pub(super) text: String,
    /// The text split where its style changes, if the row has a style.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) segments: Vec<ExtensionSegmentFrame>,
    /// Parts of the text that go to an offset of their own: the first
    /// character, how many there are, and the offset.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) parts: Vec<(usize, usize, String)>,
    /// What choosing the row does, if it runs a command.
    pub(super) command: Option<&'static str>,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionSegmentFrame {
    pub(super) text: String,
    pub(super) style: Option<&'static str>,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionFindingFrame {
    pub(super) offset: String,
    pub(super) length: String,
    pub(super) label: String,
    /// The color of the marks.
    pub(super) color: Option<&'static str>,
}

fn extension_view_frames(base: FileOffset, rows: &[ViewRow]) -> Vec<ExtensionViewFrame> {
    rows.iter()
        .map(|row| ExtensionViewFrame {
            offset: row
                .link
                .map(|(offset, _)| format!("{:08X}", base.get() + offset)),
            text: row.text.clone(),
            segments: if row.styles.is_empty() {
                Vec::new()
            } else {
                row.segments()
                    .into_iter()
                    .map(|(text, style)| ExtensionSegmentFrame {
                        text: text.to_owned(),
                        style: style.map(RowStyle::name),
                    })
                    .collect()
            },
            parts: row
                .parts
                .iter()
                .map(|part| {
                    let offset = base.get() + part.link.0;
                    (part.start, part.len, format!("{offset:08X}"))
                })
                .collect(),
            command: match &row.effect {
                Some(effect) => Some(effect.description()),
                None => row.command.map(RowCommand::description),
            },
        })
        .collect()
}

impl<S: ByteSource> Session<S> {
    /// The extension that names the format of this file, if the editor finds
    /// no executable header. The page opens it on its header command.
    pub(super) fn format_reader(&mut self) -> Option<usize> {
        let index = self.extensions.format_reader(self.editor.document_mut())?;
        self.editor.refresh_analysis();
        self.editor.executable().is_none().then_some(index)
    }

    pub(super) fn extension_entries(&self) -> Vec<ExtensionEntryFrame> {
        (0..self.extensions.len())
            .filter_map(|index| self.extensions.entry(index))
            .map(|entry| ExtensionEntryFrame {
                name: entry.name().into(),
                description: match entry {
                    Entry::Analysis(manifest) => {
                        let mut text = entry.description().to_owned();
                        if let Some(edits) = manifest.edits {
                            text.push_str(" · ");
                            text.push_str(
                                self.edit_decision(manifest).unwrap_or(edits.description()),
                            );
                        }
                        text.push_str(match self.extension_grants.requests(manifest) {
                            None => "",
                            Some(Decision::Allow) => " · requests allowed",
                            Some(Decision::Deny) => " · requests denied",
                        });
                        text.push_str(&manifest.traits());
                        text
                    }
                    _ => entry.description().into(),
                },
                block: match entry {
                    Entry::Operation { .. } => true,
                    Entry::Keys { .. } => false,
                    Entry::Analysis(manifest) => manifest.input == Input::Block,
                },
                decided: match entry {
                    Entry::Analysis(manifest) if self.extension_grants.any(manifest) => {
                        Some(manifest.protected_effects())
                    }
                    _ => None,
                },
                follows: match entry {
                    Entry::Analysis(manifest) if Follower::supports(manifest) => {
                        Some(self.follows(&manifest.id))
                    }
                    _ => None,
                },
                storage: match entry {
                    Entry::Analysis(manifest) if manifest.storage => Some(manifest.id.clone()),
                    _ => None,
                },
                version: match entry {
                    Entry::Analysis(manifest) => manifest.version.clone(),
                    Entry::Operation { .. } | Entry::Keys { .. } => String::new(),
                },
                help: match entry {
                    Entry::Analysis(manifest) => manifest.help.clone(),
                    Entry::Operation { .. } | Entry::Keys { .. } => Vec::new(),
                },
                arguments: match entry {
                    Entry::Analysis(manifest) => self.argument_frames(manifest),
                    Entry::Operation { .. } | Entry::Keys { .. } => Vec::new(),
                },
            })
            .collect()
    }

    pub(super) fn extension_command_frames(&mut self) -> Vec<ExtensionCommandFrame> {
        // Clone the small declarations before format recognition mutably reads
        // the document. This also makes one coherent catalog snapshot for the
        // whole frame even if a future runtime changes registrations later.
        let commands: Vec<_> = self
            .extensions
            .commands()
            .filter_map(|registered| {
                let extension = (0..self.extensions.len()).find(|&index| {
                    self.extensions.id(index) == Some(registered.manifest.id.as_str())
                })?;
                Some((
                    extension,
                    registered.manifest.clone(),
                    registered.command.clone(),
                    self.extension_plugins
                        .iter()
                        .find(|loaded| loaded.id == registered.manifest.id)
                        .and_then(|loaded| loaded.plugin.abi()),
                ))
            })
            .collect();
        let idle = self.editor.can_run_extension()
            && self.extension_run.is_none()
            && self.replay.is_none()
            && self.text_index.is_none();
        commands
            .into_iter()
            .map(|(extension, manifest, command, abi)| {
                let missing = self.extensions.missing_dependency(&manifest);
                let context = self
                    .editor
                    .extension_command_context(&manifest, &command, idle, true);
                let unavailable = (abi == Some(hiewbie_plugin::ABI))
                    .then(|| manifest.legacy_command_blocker(&command))
                    .flatten()
                    .or_else(|| command.unavailable_reason(context))
                    .map(str::to_owned)
                    .or_else(|| {
                        missing.map(|service| format!("Load an extension that provides {service}"))
                    });
                let arguments = command
                    .arguments
                    .iter()
                    .filter_map(|&index| manifest.arguments.get(index))
                    .map(|argument| ExtensionCommandArgumentFrame {
                        name: argument.id.clone(),
                        kind: argument.kind.name(),
                        required: false,
                        choices: argument.choices.clone(),
                    })
                    .collect();
                let asks = manifest.values_without_form(&command).is_none();
                ExtensionCommandFrame {
                    id: command.full_id(&manifest.id),
                    name: command.name,
                    description: command.description,
                    extension,
                    arguments,
                    shortcut: command.shortcut,
                    main: command.placements.contains(&CommandPlacement::Main),
                    context: command.placements.contains(&CommandPlacement::Context),
                    asks,
                    unavailable,
                }
            })
            .collect()
    }

    /// Re-resolve and run a contributed command. The full command ID, not a
    /// client-supplied catalog index, owns the dispatch decision.
    pub(super) fn start_extension_command(
        &mut self,
        id: &str,
        arguments: Vec<String>,
    ) -> Result<(), Error> {
        let registered = self
            .extensions
            .command(id)
            .ok_or_else(|| Error::Analysis("Extension command is no longer registered".into()))?;
        let manifest = registered.manifest.clone();
        let command = registered.command.clone();
        let abi = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == manifest.id)
            .and_then(|loaded| loaded.plugin.abi());
        if let Some(reason) = (abi == Some(hiewbie_plugin::ABI))
            .then(|| manifest.legacy_command_blocker(&command))
            .flatten()
        {
            return Err(Error::Analysis(reason.into()));
        }
        let missing = self.extensions.missing_dependency(&manifest);
        let idle = self.editor.can_run_extension()
            && self.extension_run.is_none()
            && self.replay.is_none()
            && self.text_index.is_none();
        let context = self
            .editor
            .extension_command_context(&manifest, &command, idle, true);
        if let Some(reason) = command.unavailable_reason(context) {
            return Err(Error::Analysis(reason.into()));
        }
        if let Some(service) = missing {
            return Err(Error::Analysis(format!(
                "Load an extension that provides {service}"
            )));
        }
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
            let name = ContributedName::architecture(&manifest.id, &view.id)
                .ok_or(Error::Unavailable("The pixels view has no valid name"))?;
            self.editor
                .pixel_view_applies(name)
                .map_err(Error::Analysis)?;
        }
        let invocation = resident
            .as_ref()
            .map_or_else(|| id.to_owned(), |view| view.full_id(&manifest.id));
        // The page sends nothing for a command that takes no values.
        let arguments = if manifest.values_without_form(&command).is_some() {
            manifest.default_arguments()
        } else {
            arguments
        };
        self.start_extension_with_invocation(&manifest, arguments, invocation, resident)
    }

    fn edit_decision(&self, manifest: &AnalysisManifest) -> Option<&'static str> {
        let decision = self
            .extension_grants
            .decision(manifest, Permission::Edits)?;
        let saved = self.extension_grants.is_saved(manifest, Permission::Edits);
        Some(match (decision, saved) {
            (Decision::Allow, true) => "edits always allowed",
            (Decision::Deny, true) => "edits never allowed",
            (Decision::Allow, false) => "edits allowed",
            (Decision::Deny, false) => "edits denied",
        })
    }

    fn argument_frames(&self, manifest: &AnalysisManifest) -> Vec<ExtensionArgumentFrame> {
        let texts = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == manifest.id)
            .and_then(|loaded| loaded.arguments.clone())
            .unwrap_or_else(|| manifest.default_arguments());
        manifest
            .arguments
            .iter()
            .zip(texts)
            .map(|(argument, text)| ExtensionArgumentFrame {
                label: argument.label.clone(),
                file_limit: argument.kind.file_limit(),
                hint: argument.kind.hint(),
                choices: argument.choices.clone(),
                text,
            })
            .collect()
    }

    /// Validate and register one complete binary `.hxe` extension. Plugins
    /// execute the same bytes whose embedded metadata and identity were read.
    pub(crate) fn register_extension(&mut self, bytes: &[u8]) {
        self.status.clear();
        self.request_failed = false;
        match self.load_extension(bytes) {
            Ok(()) => self.status = "Extension registered".into(),
            Err(error) => self.error(error),
        }
    }

    fn load_extension(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.extension_run.is_some() {
            return Err("Wait for the running extension to finish".into());
        }
        self.editor
            .dispatch(Command::OpenExtensions)
            .map_err(|error| error.to_string())?;
        let artifact = Artifact::parse(bytes).map_err(|error| error.to_string())?;
        match artifact.descriptor {
            Descriptor::Analysis(manifest) => {
                let plugin = Plugin::load(bytes, &manifest)
                    .map_err(|rejection| format!("Extension module: {rejection}"))?;
                let id = manifest.id.clone();
                self.extensions
                    .register_analysis(manifest)
                    .map_err(|error| error.to_string())?;
                self.extension_plugins.push(LoadedPlugin {
                    id,
                    plugin,
                    arguments: None,
                    files: BTreeMap::new(),
                });
                self.install_contributions();
            }
            descriptor => {
                self.extensions
                    .register_descriptor(descriptor)
                    .map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    /// Give the editor the decoders and address maps of the loaded plugins
    /// (ADR 0015).
    fn install_contributions(&mut self) {
        let plugins = || {
            self.extension_plugins
                .iter()
                .map(|loaded| std::sync::Arc::new(loaded.plugin.clone()))
        };
        let decoders = hiewbie_plugin::PluginDecoders::new(plugins(), decoder_clock);
        let maps = hiewbie_plugin::PluginAddressMaps::new(plugins(), decoder_clock);
        if decoders.is_some() || !self.editor.contributed_architectures().is_empty() {
            self.editor.set_decoders(decoders.map(|decoders| {
                std::sync::Arc::new(decoders)
                    as std::sync::Arc<dyn hiewbie_core::instructions::Decoders>
            }));
        }
        if maps.is_some() || !self.editor.address_spaces().is_empty() {
            self.editor.set_address_maps(maps.map(|maps| {
                std::sync::Arc::new(maps)
                    as std::sync::Arc<dyn hiewbie_core::address_map::AddressMaps>
            }));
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

    /// The manifest of a decoder with its place in the list and the argument of
    /// its `config=` line.
    fn decoder_argument(&self, name: ContributedName) -> Option<(usize, &AnalysisManifest, usize)> {
        (0..self.extensions.len()).find_map(|index| match self.extensions.entry(index) {
            Some(Entry::Analysis(manifest)) if manifest.id == name.plugin() => {
                let mut decoders = manifest.contributions.decoders.iter();
                let decoder = decoders.find(|decoder| decoder.id == name.local())?;
                Some((index, manifest, decoder.config?))
            }
            _ => None,
        })
    }

    /// The file that a decoder needs, for the page.
    pub(super) fn decoder_file(
        &self,
        architecture: &ContributedArchitecture,
    ) -> Option<DecoderFileFrame> {
        let (extension, _, argument) = self.decoder_argument(architecture.name)?;
        Some(DecoderFileFrame {
            label: architecture.config.clone()?,
            limit: MAX_DECODER_CONFIG_BYTES,
            title: self
                .editor
                .decoder_setup(architecture.name)
                .map(|(setup, _)| setup.title.clone()),
            extension,
            argument,
        })
    }

    /// Give the decoder the file that the page sent, with record 0 at the
    /// cursor, and show Decode.
    pub(super) fn configure_decoder(&mut self, decoder: &str) -> Result<(), Error> {
        let wrong = |reason: &str| Error::Analysis(reason.into());
        let name = ContributedName::parse_architecture(decoder)
            .ok_or_else(|| wrong("The decoder has no valid name"))?;
        let (_, manifest, argument) = self
            .decoder_argument(name)
            .ok_or_else(|| wrong("The decoder does not ask for a file"))?;
        let id = manifest.id.clone();
        let file = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == id)
            .and_then(|loaded| loaded.files.get(&argument))
            .ok_or_else(|| wrong("Choose a file for the decoder"))?;
        self.editor.configure_decoder(name, file)?;
        self.editor.dispatch(Command::SetMode(ViewMode::Code))?;
        self.status = "Decoder selection applied".into();
        Ok(())
    }

    /// Keep the bytes of a file the user chose for an argument, until the next
    /// choice or until the module goes.
    pub(crate) fn set_extension_file(&mut self, index: usize, argument: usize, bytes: Vec<u8>) {
        let wanted = match self.extensions.entry(index) {
            Some(Entry::Analysis(manifest)) => manifest
                .arguments
                .get(argument)
                .and_then(|argument| argument.kind.file_limit())
                .filter(|&limit| bytes.len() <= limit)
                .map(|_| manifest.id.clone()),
            _ => None,
        };
        let plugin = wanted.and_then(|id| {
            self.extension_plugins
                .iter_mut()
                .find(|loaded| loaded.id == id)
        });
        match plugin {
            Some(plugin) => {
                plugin.files.insert(argument, bytes);
            }
            None => self.error("This extension does not ask for the file"),
        }
    }

    /// Run a module with what the user entered for its arguments.
    pub(super) fn start_extension(
        &mut self,
        manifest: &AnalysisManifest,
        texts: Vec<String>,
    ) -> Result<(), Error> {
        self.start_extension_with_invocation(manifest, texts, String::new(), None)
    }

    fn start_extension_with_invocation(
        &mut self,
        manifest: &AnalysisManifest,
        texts: Vec<String>,
        invocation: String,
        resident: Option<ResidentView>,
    ) -> Result<(), Error> {
        if self.extension_run.is_some() {
            return Err(Error::Analysis("An extension is already running".into()));
        }
        let plugin = self
            .extension_plugins
            .iter_mut()
            .find(|loaded| loaded.id == manifest.id)
            .ok_or_else(|| Error::Analysis("Extension module is no longer loaded".into()))?;
        let arguments = manifest
            .argument_values(&texts, &mut |index, _, _| {
                plugin
                    .files
                    .get(&index)
                    .cloned()
                    .ok_or_else(|| "choose a file".into())
            })
            .map_err(|(_, error)| Error::Analysis(error))?;
        plugin.arguments = Some(texts);
        let initial_context = plugin_context(
            &self.editor,
            1,
            if resident.is_some() {
                abi2::FOCUS_RESIDENT_VIEW
            } else {
                abi2::FOCUS_EDITOR
            },
            self.extension_view,
        );
        let Started {
            analysis,
            revision,
            base,
            input,
        } = self.start_module(
            manifest,
            Given {
                arguments,
                view: self.extension_view,
                invocation,
                context: Some(initial_context),
                ..Given::default()
            },
        )?;
        self.extension_ticket = self.extension_ticket.wrapping_add(1);
        self.extension_results = None;
        self.extension_run = Some(ExtensionRun {
            ticket: self.extension_ticket,
            manifest: manifest.clone(),
            revision,
            source: Some(RunSource { base, input }),
            resident: resident.map(|view| ResidentRun {
                view,
                context: initial_context,
                opening: true,
            }),
            screen: false,
            analysis,
            requests: Requests::default(),
        });
        self.status = self.running_status();
        Ok(())
    }

    /// Start an instance of a module on the document as it is now, with its
    /// private data and the services of the other modules.
    fn start_module(
        &mut self,
        manifest: &AnalysisManifest,
        given: Given,
    ) -> Result<Started, Error> {
        let modules = self.extension_plugins.iter().map(|loaded| &loaded.plugin);
        let services = hiewbie_plugin::services(manifest, modules).map_err(Error::Analysis)?;
        let plugin = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == manifest.id)
            .ok_or_else(|| Error::Analysis("Extension module is no longer loaded".into()))?;
        let state = self.extension_data.get(&manifest.id);
        hiewbie_plugin::start(
            &plugin.plugin,
            manifest,
            &mut self.editor,
            Given {
                state: state.cloned().unwrap_or_default(),
                services,
                ..given
            },
        )
        .map_err(|error| match error {
            StartError::Input(error) => error,
            StartError::Plugin(_) => Error::Analysis(error.to_string()),
        })
    }

    pub(super) fn running_status(&self) -> String {
        let name = self.extension_run.as_ref().map(|run| &run.manifest.name);
        name.map_or_else(String::new, |name| format!("Running {name} · Esc cancels"))
    }

    /// Run one fuel slice. `elapsed_ms` is the worker's time since the run
    /// started; the runtime enforces its deadline with it.
    pub(super) fn step_extension(&mut self, ticket: u32, elapsed_ms: u32) -> Result<(), Error> {
        let run = self
            .extension_run
            .as_mut()
            .filter(|run| run.ticket == ticket)
            .ok_or(Error::Unavailable("Run the extension again"))?;
        let (editor, revision) = (&mut self.editor, &run.revision);
        let result = run.analysis.step(
            Duration::from_millis(u64::from(elapsed_ms)),
            &mut |offset, out| {
                editor
                    .read_for_extension(revision, FileOffset::new(offset), out)
                    .map_err(|error| error.to_string())
            },
        );
        let Some(result) = result else {
            let News { progress, report } = run.analysis.take_news();
            if let Some(progress) = progress {
                self.status = format!("{}: {progress} · Esc cancels", run.manifest.name);
            }
            if let Some((report, source)) = report.zip(run.source.as_ref()) {
                let earlier = self
                    .extension_results
                    .as_ref()
                    .map_or(0, |results| results.earlier + 1);
                self.extension_results = Some(ExtensionResults {
                    return_row: None,
                    ticket,
                    manifest: run.manifest.clone(),
                    message: report.message,
                    base: source.base,
                    revision: run.revision.clone(),
                    findings: report.findings,
                    view: report.view,
                    derived: None,
                    proposal: None,
                    guest: None,
                    unavailable: Vec::new(),
                    live: true,
                    earlier,
                    problem: None,
                    cells: false,
                });
            }
            self.check_extension_request();
            return Ok(());
        };
        let Some(ExtensionRun {
            ticket,
            manifest,
            revision,
            source,
            resident,
            screen,
            analysis,
            ..
        }) = self.extension_run.take()
        else {
            return Ok(());
        };
        if let Ok(Report {
            stored: Some(data), ..
        }) = &result
        {
            self.keep_extension_data(&manifest.id, data.clone());
        }
        if screen {
            return self.finish_screen_run(analysis, revision, result);
        }
        if let Some(resident) = resident {
            return self.finish_resident_extension(
                ticket, manifest, revision, source, resident, analysis, result,
            );
        }
        let Some(run) = source else {
            let report = result.map_err(|rejection| {
                Error::Analysis(format!("Extension: {rejection}; {VIEW_STOPPED}"))
            })?;
            self.status.clear();
            if let Some(results) = &mut self.extension_results {
                results.ticket = ticket;
                results.guest = report.interactive.then_some(analysis);
                results.unavailable = report.unavailable;
                results.message = report.message;
                results.findings = report.findings;
                results.view = report.view;
                results.derived = report.derived;
                results.problem = report.problem;
            }
            return Ok(());
        };
        let earlier = self.extension_results.take();
        let report = result.map_err(|rejection| {
            if rejection.is_stop() {
                self.extension_results = earlier.map(ExtensionResults::incomplete);
            }
            Error::Analysis(format!("Extension: {rejection}"))
        })?;
        self.status.clear();
        let mut proposal = match report.edited {
            Some(_) if let Some(reason) = self.editor.extension_edit_blocker(&manifest) => {
                self.status = format!("Proposed changes discarded: {reason}");
                None
            }
            Some(edited) => ProposedEdit::new(
                self.editor.document_mut(),
                run.base,
                revision.clone(),
                run.input,
                edited,
            )?,
            None => None,
        };
        let edits = Permission::Edits;
        let saved = self.extension_grants.is_saved(&manifest, edits);
        let lasting = if saved {
            "always allowed"
        } else {
            "allowed this session"
        };
        match (&proposal, self.extension_grants.decision(&manifest, edits)) {
            (Some(edit), Some(Decision::Allow)) => {
                let staged = self.stage_extension_edit(edit);
                if staged.is_ok() {
                    self.status = format!(
                        "{}; {} edits {lasting} · F9 saves",
                        edit.staged(),
                        manifest.name
                    );
                    return Ok(());
                }
                proposal = None;
                self.extension_results = Some(ExtensionResults {
                    return_row: None,
                    ticket,
                    manifest,
                    message: report.message,
                    base: run.base,
                    revision,
                    findings: report.findings,
                    view: report.view,
                    derived: report.derived,
                    proposal,
                    guest: report.interactive.then_some(analysis),
                    unavailable: report.unavailable,
                    live: false,
                    earlier: 0,
                    problem: report.problem,
                    cells: false,
                });
                return staged;
            }
            (Some(_), Some(Decision::Deny)) => {
                self.status = if saved {
                    "Proposed changes discarded: edits never allowed".into()
                } else {
                    "Proposed changes discarded: edits denied this session".into()
                };
                proposal = None;
            }
            _ => {}
        }
        // The innermost field with the byte at the cursor.
        let at_cursor = self
            .editor
            .cursor()
            .get()
            .checked_sub(run.base.get())
            .and_then(|offset| field_at(&report.view, offset));
        self.extension_results = Some(ExtensionResults {
            return_row: at_cursor,
            ticket,
            manifest,
            message: report.message,
            base: run.base,
            revision,
            findings: report.findings,
            view: report.view,
            derived: report.derived,
            proposal,
            guest: report.interactive.then_some(analysis),
            unavailable: report.unavailable,
            live: false,
            earlier: 0,
            problem: report.problem,
            cells: false,
        });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_resident_extension(
        &mut self,
        ticket: u32,
        manifest: AnalysisManifest,
        revision: DocumentRevision,
        source: Option<RunSource>,
        target: ResidentRun,
        analysis: Analysis,
        result: Result<Report, hiewbie_plugin::Rejection>,
    ) -> Result<(), Error> {
        let pixel_view = (target.view.kind == ResidentViewKind::Pixels)
            .then(|| ContributedName::architecture(&manifest.id, &target.view.id))
            .flatten();
        let mut report = match result {
            Ok(report) => report,
            Err(error) => {
                // A pixels view whose plugin failed does not open again for
                // this document.
                if let Some(name) = pixel_view
                    && error != hiewbie_plugin::Rejection::Canceled
                {
                    self.editor.stop_pixel_view(name, error.to_string());
                }
                if target.opening {
                    return Err(Error::Analysis(format!("Extension: {error}")));
                }
                if let Some(resident) = &mut self.extension_resident {
                    resident.guest = None;
                    resident.stopped = Some(format!("Extension: {error}"));
                }
                self.status = format!("{} stopped: {error}", manifest.name);
                return Ok(());
            }
        };
        // Only the reply of a pixels view to a key proposes bytes.
        let edited = report.edited.take();
        if (edited.is_some() && pixel_view.is_none()) || report.derived.is_some() {
            return Err(Error::Analysis(
                "A resident view cannot propose an edit or derived file".into(),
            ));
        }
        if target.opening {
            let source = source.ok_or_else(|| {
                Error::Analysis("Resident view opening lost its document source".into())
            })?;
            let at_cursor = self
                .editor
                .cursor()
                .get()
                .checked_sub(source.base.get())
                .and_then(|offset| field_at(&report.view, offset));
            self.extension_resident = Some(ResidentExtension {
                manifest,
                view: target.view,
                ticket,
                revision,
                base: source.base,
                context: target.context,
                report,
                guest: Some(analysis),
                selected: at_cursor.unwrap_or(0),
                column: 0,
                focused: true,
                stopped: None,
                pixels: pixel_view.map(|_| pixels::PixelState::new()),
            });
        } else if let Some(resident) = &mut self.extension_resident
            && resident.view.id == target.view.id
        {
            resident.ticket = ticket;
            resident.revision = revision.clone();
            let cursor = target.context.document.cursor;
            let moved = resident.context.document.cursor != cursor;
            resident.context = target.context;
            resident.selected = field_row(
                &resident.report.view,
                resident.selected,
                &report.view,
                moved
                    .then(|| cursor.checked_sub(resident.base.get()))
                    .flatten(),
            );
            let message = report.message.clone();
            let shown = std::mem::replace(&mut resident.report, report);
            if let Some(state) = &mut resident.pixels {
                if edited.is_some() {
                    // The view shows the cells as they would be until the
                    // user decides.
                    if let Some(grid) = shown.pixels {
                        state.before.get_or_insert((grid, shown.message));
                    }
                }
                if let Some(grid) = &resident.report.pixels {
                    state.cursor = state.cursor.fit(grid);
                }
            }
            resident.guest = Some(analysis);
            resident.stopped = None;
            if let Some(edited) = edited {
                self.status.clear();
                return self.review_cells(ticket, edited, revision, message);
            }
        }
        // A pixels view redraws after its own staged edit; the status keeps
        // what the decision said, but not the progress of this run.
        if target.opening || pixel_view.is_none() || self.status.ends_with("· Esc cancels") {
            self.status.clear();
        }
        Ok(())
    }

    fn stage_extension_edit(&mut self, proposal: &ProposedEdit) -> Result<(), Error> {
        self.capture_viewport();
        self.editor.apply_extension_edit(proposal)?;
        self.extension_results = None;
        self.low_nibble = false;
        self.ascii_input = false;
        Ok(())
    }

    /// Record a decision for its scope. A saved decision needs page storage.
    pub(super) fn record_decision(
        &mut self,
        manifest: &AnalysisManifest,
        permission: Permission<'_>,
        decision: Decision,
        scope: DecisionScope,
    ) -> Result<(), Error> {
        match scope {
            DecisionScope::Once => Ok(()),
            DecisionScope::Session => self.extension_grants.set(manifest, permission, decision),
            DecisionScope::Saved if !self.extension_decision_storage => Err(Error::Unavailable(
                "This browser cannot store decisions; choose Allow or Deny",
            )),
            DecisionScope::Saved => {
                self.extension_grants.save(manifest, permission, decision)?;
                self.extension_decisions_changed = true;
                Ok(())
            }
        }
    }

    /// Stage the proposal the user reviewed as one undoable command, and
    /// allow the module's later proposals for the chosen scope. A failure to
    /// record the decision keeps the proposal; a failure to stage drops it
    /// and keeps the findings.
    pub(super) fn apply_extension_edit(
        &mut self,
        ticket: u32,
        scope: DecisionScope,
    ) -> Result<(), Error> {
        if self.reviews_screen(ticket) {
            return self.decide_screen_edit(ticket, Decision::Allow, scope);
        }
        let manifest = self.pending_proposal_manifest(ticket)?;
        self.record_decision(&manifest, Permission::Edits, Decision::Allow, scope)?;
        let (proposal, _) = self.take_proposal(ticket)?;
        let cells = self
            .extension_results
            .as_ref()
            .is_some_and(|results| results.cells);
        if !cells {
            self.stage_extension_edit(&proposal)?;
        }
        let staged = proposal.staged();
        let name = &manifest.name;
        let status = match scope {
            DecisionScope::Once => {
                format!("{staged} · F9 saves the browser session · Undo reverts")
            }
            DecisionScope::Session => {
                format!("{staged}; {name} edits allowed this session · F9 saves")
            }
            DecisionScope::Saved => {
                format!("{staged}; {name} edits always allowed · F9 saves")
            }
        };
        if cells {
            return self.stage_cells(&proposal, status);
        }
        self.status = status;
        Ok(())
    }

    /// Discard the proposal, and the module's later proposals for the chosen
    /// scope.
    pub(super) fn discard_extension_edit(
        &mut self,
        ticket: u32,
        scope: DecisionScope,
    ) -> Result<(), Error> {
        if self.reviews_screen(ticket) {
            return self.decide_screen_edit(ticket, Decision::Deny, scope);
        }
        let manifest = self.pending_proposal_manifest(ticket)?;
        self.record_decision(&manifest, Permission::Edits, Decision::Deny, scope)?;
        self.take_proposal(ticket)?;
        let status = match scope {
            DecisionScope::Once => "Changes discarded; the document is unchanged",
            DecisionScope::Session => "Changes discarded; edits denied this session",
            DecisionScope::Saved => "Changes discarded; edits never allowed until forgotten",
        };
        // A review of cells closes to the pixels view, which shows the
        // grid from before the proposal.
        self.discard_cells(status.into());
        Ok(())
    }

    fn pending_proposal_manifest(&self, ticket: u32) -> Result<AnalysisManifest, Error> {
        self.extension_results
            .as_ref()
            .filter(|results| results.ticket == ticket && results.proposal.is_some())
            .map(|results| results.manifest.clone())
            .ok_or(Error::Unavailable("Run the extension again"))
    }

    /// Remember the data for later runs, and let the page store it.
    fn keep_extension_data(&mut self, id: &str, data: Vec<u8>) {
        if data.is_empty() {
            self.extension_data.remove(id);
        } else {
            self.extension_data.insert(id.into(), data);
        }
        self.extension_data_changed = Some(id.into());
    }

    /// Replace the data of an extension with what the page stored. Another
    /// tab or file may have changed it since the last run here.
    pub(super) fn set_extension_data(&mut self, id: &str, data: &str) -> Result<(), Error> {
        let keeps_data = (0..self.extensions.len()).any(|index| {
            matches!(self.extensions.entry(index), Some(Entry::Analysis(manifest))
                if manifest.id == id && manifest.storage)
        });
        if !keeps_data {
            return Err(Error::Unavailable("This extension keeps no data"));
        }
        let data = hex_bytes(data)
            .filter(|data| data.len() <= MAX_STATE_BYTES)
            .ok_or(Error::Unavailable("The stored extension data is damaged"))?;
        self.extension_data.insert(id.into(), data);
        Ok(())
    }

    pub(super) fn changed_extension_data(&mut self) -> Option<ExtensionDataFrame> {
        let id = self.extension_data_changed.take()?;
        let data = self.extension_data.get(&id).map_or(&[][..], Vec::as_slice);
        Some(ExtensionDataFrame {
            data: hex_text(data),
            id,
        })
    }

    /// Remove what the page keeps for a catalog entry: its private data and
    /// the session and saved decisions about it.
    pub(super) fn forget_extension(&mut self, index: usize) -> Result<(), Error> {
        let Some(Entry::Analysis(manifest)) = self.extensions.entry(index) else {
            return Err(Error::Unavailable("Nothing is kept for this command"));
        };
        let manifest = manifest.clone();
        let removed = format!("Removed the private data of {}", manifest.name);
        if manifest.storage {
            self.keep_extension_data(&manifest.id, Vec::new());
            self.status.clone_from(&removed);
        }
        if manifest.needs_decisions() || !manifest.storage {
            self.forget_extension_decision(&manifest);
            if manifest.storage {
                self.status = format!("{removed}; {}", self.status);
            }
        }
        Ok(())
    }

    fn forget_extension_decision(&mut self, manifest: &AnalysisManifest) {
        let (id, name) = (&manifest.id, &manifest.name);
        if !self.extension_grants.any(manifest) {
            self.status = format!("No decision for {name}");
            return;
        }
        if self.extension_grants.forget(id) {
            self.extension_decisions_changed = true;
        }
        self.status = format!("{name} asks again before {}", manifest.protected_effects());
    }

    /// Replace the saved decisions with the ones the page stored, and allow
    /// saving new ones.
    pub(super) fn restore_extension_decisions(
        &mut self,
        records: &[SavedDecision],
    ) -> Result<(), Error> {
        self.extension_decision_storage = true;
        self.extension_grants.restore(records)
    }

    /// The current message, or the label of a visible mark at the cursor.
    pub(super) fn cursor_status(&self) -> String {
        if !self.status.is_empty() {
            return self.status.clone();
        }
        self.editor
            .extension_label(self.editor.cursor())
            .map(|(owner, label)| format!("[{owner}] {label}"))
            .unwrap_or_default()
    }

    fn follows(&self, id: &str) -> bool {
        self.extension_follower
            .as_ref()
            .is_some_and(|follower| follower.id() == id)
    }

    /// Let an extension follow the cursor, or stop the one that does.
    pub(super) fn toggle_extension_follow(&mut self, index: usize) -> Result<(), Error> {
        let Some(Entry::Analysis(manifest)) = self.extensions.entry(index) else {
            return Err(Error::Unavailable(
                "Only analysis extensions can follow the cursor",
            ));
        };
        let name = manifest.name.clone();
        if self.follows(&manifest.id) {
            self.stop_following();
            self.status = format!("{name} no longer follows the cursor");
            return Ok(());
        }
        let follower = Follower::new(manifest.clone()).map_err(Error::Unavailable)?;
        self.stop_following();
        self.extension_follower = Some(follower);
        self.status = format!("{name} follows the cursor");
        Ok(())
    }

    fn stop_following(&mut self) {
        self.extension_follower = None;
        self.editor.clear_followed_marks();
    }

    /// The worker steps the follower while this is set and it has no other
    /// work.
    pub(super) fn extension_follow_pending(&self) -> bool {
        self.extension_run.is_none()
            && self.replay.is_none()
            && self
                .extension_follower
                .as_ref()
                .is_some_and(|follower| follower.is_pending(&self.editor))
    }

    /// Run one fuel slice of the extension that follows the cursor.
    /// `previous` is how long the last step took.
    pub(crate) fn step_extension_follow(&mut self, previous: Duration) -> FollowStep {
        if !self.extension_follow_pending() {
            return FollowStep::Idle;
        }
        let Some(follower) = &mut self.extension_follower else {
            return FollowStep::Idle;
        };
        let Some(loaded) = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == follower.id())
        else {
            self.stop_following();
            return FollowStep::Changed;
        };
        follower.add_time(previous);
        let modules = self.extension_plugins.iter().map(|loaded| &loaded.plugin);
        let step = follower.step(&loaded.plugin, modules, &mut self.editor);
        if let FollowStep::Failed(reason) = &step {
            let message = format!("{} no longer follows the cursor: {reason}", follower.name());
            self.stop_following();
            self.error(message);
        }
        step
    }

    /// A running analysis or a pending edit review owns the dialog. Preserve
    /// ownership so that cleanup can reappear when the results take focus.
    fn finding_actions(&self, results: &ExtensionResults) -> ExtensionFindingActions {
        let mut actions = self
            .editor
            .extension_finding_actions(&results.manifest.id, !results.findings.is_empty());
        if self.extension_run.is_some() || results.proposal.is_some() {
            actions.can_mark = false;
            actions.can_keep = false;
        }
        actions
    }

    /// Mark the findings in the views, or clear marks they already show.
    pub(super) fn toggle_extension_marks(&mut self, ticket: u32) -> Result<(), Error> {
        let results = self
            .extension_results
            .as_ref()
            .filter(|results| results.ticket == ticket)
            .ok_or(Error::Unavailable("Run the extension again"))?;
        let owner = &results.manifest.id;
        let actions = self.finding_actions(results);
        if !actions.can_mark {
            return Err(Error::Unavailable("Mark is unavailable for this report"));
        }
        if actions.marked {
            self.editor.clear_extension_marks(Some(owner));
            self.status = "Marks cleared".into();
            return Ok(());
        }
        let marks = hiewbie_plugin::marks(results.base, &results.findings);
        let count = marks.len();
        let revision = results.revision.clone();
        self.editor.set_extension_marks(owner, revision, marks)?;
        self.status = format!("Marked {count} findings until the document changes");
        Ok(())
    }

    /// Add the findings to the annotations, or remove them.
    pub(super) fn keep_extension_findings(&mut self, ticket: u32) -> Result<(), Error> {
        let results = self
            .extension_results
            .as_ref()
            .filter(|results| results.ticket == ticket)
            .ok_or(Error::Unavailable("Run the extension again"))?;
        let actions = self.finding_actions(results);
        if !actions.can_keep {
            return Err(Error::Unavailable("Keep is unavailable for this report"));
        }
        let kept = self.editor.toggle_extension_findings(
            &results.manifest.id,
            results.revision.clone(),
            hiewbie_plugin::marks(results.base, &results.findings),
        )?;
        self.status = kept.summary();
        Ok(())
    }

    fn take_proposal(&mut self, ticket: u32) -> Result<(ProposedEdit, AnalysisManifest), Error> {
        let results = self
            .extension_results
            .as_mut()
            .filter(|results| results.ticket == ticket)
            .ok_or(Error::Unavailable("Run the extension again"))?;
        let proposal = results
            .proposal
            .take()
            .ok_or(Error::Unavailable("Run the extension again"))?;
        Ok((proposal, results.manifest.clone()))
    }

    pub(crate) fn extension_running(&self, ticket: u32) -> bool {
        self.extension_run
            .as_ref()
            .is_some_and(|run| run.ticket == ticket)
    }

    /// Whether the run waits for the user or for a server.
    pub(crate) fn extension_waits(&self, ticket: u32) -> bool {
        self.extension_run
            .as_ref()
            .is_some_and(|run| run.ticket == ticket && run.analysis.wanted().is_some())
    }

    pub(super) fn cancel_extension(&mut self) {
        if let Some(run) = self.extension_run.take() {
            if run.screen {
                self.status.clear();
                self.cancel_screen_run();
                return;
            }
            self.status = if run.source.is_some() {
                // What it showed early is still right.
                let earlier = self.extension_results.take();
                self.extension_results = earlier.map(ExtensionResults::incomplete);
                "Extension canceled; the document is unchanged".into()
            } else {
                format!("Canceled; {VIEW_STOPPED}")
            };
        }
    }

    /// Pass a key on a view row to the guest. `extension_step` then runs it
    /// under a new ticket, and its report replaces the view. A function key
    /// that asks for an argument comes with its new `value`.
    pub(super) fn start_extension_view_event(
        &mut self,
        ticket: u32,
        index: usize,
        column: usize,
        key: &str,
        value: Option<String>,
    ) -> Result<(), Error> {
        let mut characters = key.chars();
        let key = match (key, characters.next(), characters.next()) {
            ("Enter", ..) => Some(ViewKey::Enter),
            (_, Some(character), None) => ViewKey::from_char(character),
            (name, ..) => ActionKey::parse(name).map(ViewKey::Action),
        }
        .ok_or(Error::Unavailable("Extension views do not take this key"))?;
        let event = ViewEvent {
            row: index,
            column,
            key,
        };
        let results = self
            .extension_results
            .as_ref()
            .filter(|results| results.ticket == ticket);
        let asked = match (key, results) {
            (ViewKey::Action(key), Some(results)) => results
                .manifest
                .action(key)
                .and_then(|action| Some((action.asks?, results.manifest.asking(action)?))),
            _ => None,
        };
        match (asked, value) {
            (None, None) => self.start_extension_event(ticket, event, None),
            (Some((index, manifest)), Some(text)) => {
                let values = manifest
                    .argument_values(std::slice::from_ref(&text), &mut |_, _, _| {
                        Err("a view cannot ask for a file".into())
                    })
                    .map_err(|(_, error)| Error::Analysis(error))?;
                let value = values.into_iter().next().unwrap_or_default();
                self.start_extension_event(ticket, event, Some((index, value)))?;
                let id = &manifest.id;
                let mut plugins = self.extension_plugins.iter_mut();
                if let Some(loaded) = plugins.find(|loaded| loaded.id == *id) {
                    let texts = loaded
                        .arguments
                        .get_or_insert_with(|| manifest.default_arguments());
                    if let Some(old) = texts.get_mut(index) {
                        *old = text;
                    }
                }
                Ok(())
            }
            (Some(_), None) => Err(Error::Unavailable("This key asks for a value")),
            (None, Some(_)) => Err(Error::Unavailable("This key takes no value")),
        }
    }

    /// Keep the new size of the view, and tell it to the module that asked for
    /// it. Its answer replaces the view, as after a key.
    pub(super) fn resize_extension_view(
        &mut self,
        ticket: u32,
        index: usize,
        column: usize,
        size: ViewSize,
    ) -> Result<(), Error> {
        let changed = std::mem::replace(&mut self.extension_view, size) != size;
        let answers = self.extension_results.as_ref().is_some_and(|results| {
            results.ticket == ticket && results.manifest.view && results.guest.is_some()
        });
        if !changed || !answers {
            return Ok(());
        }
        self.start_extension_event(
            ticket,
            ViewEvent {
                row: index,
                column,
                key: ViewKey::Resized,
            },
            None,
        )
    }

    /// `argument` is the index and the new value of one argument.
    fn start_extension_event(
        &mut self,
        ticket: u32,
        event: ViewEvent,
        argument: Option<(usize, Vec<u8>)>,
    ) -> Result<(), Error> {
        let results = self
            .extension_results
            .as_mut()
            .filter(|results| results.ticket == ticket && results.proposal.is_none())
            .ok_or(Error::Unavailable("Run the extension again"))?;
        if event.row >= results.view.len() {
            return Err(Error::Unavailable("The row is no longer listed"));
        }
        if let ViewKey::Action(key) = event.key {
            let mut actions = results.manifest.actions.iter();
            if !actions.any(|action| action.key == key) || results.unavailable(key).is_some() {
                return Err(Error::Unavailable("This view does not take this key now"));
            }
        }
        let mut analysis = results
            .guest
            .take()
            .ok_or(Error::Unavailable("This view does not take keys"))?;
        analysis.set_view(self.extension_view);
        if let Some((index, value)) = argument {
            analysis.set_argument(index, value);
        }
        if !analysis.event(event) {
            return Err(Error::Unavailable("This view does not take keys"));
        }
        self.extension_ticket = self.extension_ticket.wrapping_add(1);
        self.extension_run = Some(ExtensionRun {
            ticket: self.extension_ticket,
            manifest: results.manifest.clone(),
            revision: results.revision.clone(),
            source: None,
            resident: None,
            screen: false,
            analysis,
            requests: Requests::default(),
        });
        Ok(())
    }

    /// Go to a reported range. The jump records a return position, as other
    /// list navigation does.
    pub(super) fn open_extension_finding(
        &mut self,
        ticket: u32,
        index: usize,
    ) -> Result<(), Error> {
        let results = self
            .extension_results
            .as_ref()
            .filter(|results| results.ticket == ticket)
            .ok_or(Error::Unavailable("Run the extension again"))?;
        let finding = results
            .findings
            .get(index)
            .ok_or(Error::Unavailable("The finding is no longer listed"))?;
        let offset = results
            .base
            .get()
            .checked_add(finding.offset)
            .map(FileOffset::new)
            .ok_or(Error::Unavailable("The finding lies beyond the file"))?;
        self.capture_viewport();
        self.dispatch(Command::GotoFileTarget(offset))?;
        self.extension_results = None;
        self.status = format!("Extension finding at {:016X}", offset.get());
        Ok(())
    }

    fn enter_member(&mut self, editor: hiewbie_core::Editor<S>) {
        let mut next = Self::with_editor(editor);
        next.editor.set_file_name(
            &next
                .editor
                .member_origin()
                .map(|origin| origin.label())
                .unwrap_or_default(),
        );
        next.columns = self.columns;
        next.rows = self.rows;
        next.inspector_enabled = self.inspector_enabled;
        next.instruction_descriptions = self.instruction_descriptions;
        next.text_options = self.text_options;
        next.extension_ticket = self.extension_ticket;
        next.extension_view = self.extension_view;
        next.extensions = self.extensions.clone();
        // Share validated modules, never guest instances or file arguments.
        next.extension_plugins = self
            .extension_plugins
            .iter()
            .map(|loaded| LoadedPlugin {
                id: loaded.id.clone(),
                plugin: loaded.plugin.clone(),
                arguments: None,
                files: BTreeMap::new(),
            })
            .collect();
        next.extension_data = std::mem::take(&mut self.extension_data);
        next.install_contributions();
        let parent = std::mem::replace(self, next);
        self.member_parent = Some(Box::new(parent));
    }

    pub(super) fn return_from_member(&mut self) {
        if let Some(mut parent) = self.member_parent.take() {
            parent.columns = self.columns;
            parent.rows = self.rows;
            parent.extension_data = std::mem::take(&mut self.extension_data);
            // Neither queued actions from the old list nor child events may
            // act on the restored panel.
            parent.extension_ticket = self.extension_ticket.wrapping_add(1);
            if let Some(results) = &mut parent.extension_results {
                results.ticket = parent.extension_ticket;
            }
            *self = *parent;
        }
    }

    /// Go to the range of a view row, or of its part at `column`, recording a
    /// return position, or run the row's command on it. The panel closes
    /// before the command runs, so its ticket cannot run it again.
    pub(super) fn open_extension_view_row(
        &mut self,
        ticket: u32,
        index: usize,
        column: usize,
    ) -> Result<(), Error> {
        let results = self
            .extension_results
            .as_ref()
            .filter(|results| results.ticket == ticket)
            .ok_or(Error::Unavailable("Run the extension again"))?;
        let row = results
            .view
            .get(index)
            .ok_or(Error::Unavailable("The row is no longer listed"))?;
        match &row.effect {
            // The results stay, so the page can go back to them.
            Some(RowEffect::OpenLink(url)) => {
                self.extension_link = Some(url.clone());
                return Ok(());
            }
            Some(RowEffect::SetModified(_)) => {
                return Err(Error::Unavailable(
                    "A browser cannot change the time of a file",
                ));
            }
            None => {}
        }
        let part = row.part_at(column).map(|part| row.parts[part].link);
        let range = match part.or(row.link) {
            Some((offset, len)) => {
                let offset = results.base.get().checked_add(offset);
                let offset = offset.ok_or(Error::Unavailable("The row lies beyond the file"))?;
                let offset = FileOffset::new(offset);
                Some(FileRange { offset, len })
            }
            None => None,
        };
        if let Some(command) = row.command {
            if let RowCommand::Member(view) = command {
                if results.live || self.extension_run.is_some() {
                    return Err(Error::Unavailable("Wait for the extension to finish"));
                }
                let source = range.ok_or(Error::Unavailable("The image has no source range"))?;
                let child = self.editor.open_extension_member(
                    &results.revision,
                    source,
                    view,
                    results.derived.as_deref(),
                    || false,
                )?;
                if let Some(parent) = &mut self.extension_results {
                    parent.return_row = Some(index);
                }
                self.enter_member(child);
                return Ok(());
            }
            // The page has an action for a command that opens a dialog.
            let page = match command {
                RowCommand::Plain(plain) => match support(plain.name) {
                    Support::Unsupported(reason) => return Err(Error::Unavailable(reason)),
                    Support::Editor => None,
                    Support::FileSessions => Some("file.history"),
                    Support::Macro => Some("macro.play"),
                    _ => Some(plain.name),
                },
                _ => None,
            };
            let mut commands =
                self.editor
                    .prepare_extension_command(&results.revision, range, command)?;
            if page.is_some() {
                commands.pop();
            }
            self.capture_viewport();
            self.extension_results = None;
            for command in commands {
                self.dispatch(command)?;
            }
            self.status = match range {
                Some(range) => format!("Extension row at {:016X}", range.offset.get()),
                None => format!("An extension row {}", command.description()),
            };
            self.extension_action = page;
            return Ok(());
        }
        let offset = range
            .ok_or(Error::Unavailable("This row has no address"))?
            .offset;
        self.capture_viewport();
        self.dispatch(Command::GotoFileTarget(offset))?;
        self.extension_results = None;
        self.status = format!("Extension view row at {:016X}", offset.get());
        Ok(())
    }

    pub(super) fn close_extension_results(&mut self) {
        if self
            .extension_results
            .as_ref()
            .is_some_and(|results| results.cells)
        {
            // Closing the review of cells discards the proposal.
            self.discard_cells("Changes discarded; the document is unchanged".into());
            return;
        }
        self.extension_results = None;
    }

    /// Start one coalesced resident update after ordinary editor state
    /// changed. The previous report stays visible while the worker runs.
    pub(super) fn schedule_resident_extension(&mut self) {
        if self.extension_run.is_some() {
            return;
        }
        let Some((old, subscriptions, focused)) = self
            .extension_resident
            .as_ref()
            .map(|view| (view.context, view.view.subscriptions.clone(), view.focused))
        else {
            return;
        };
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
        if events != 0 {
            self.begin_resident_update(events, context);
        }
    }

    fn begin_resident_update(&mut self, events: u32, context: ContextSnapshot) {
        let revision = match self.editor.document().revision() {
            Ok(revision) => revision,
            Err(error) => {
                self.status = error.to_string();
                return;
            }
        };
        let Some(resident) = &mut self.extension_resident else {
            return;
        };
        let Some(mut analysis) = resident.guest.take() else {
            return;
        };
        analysis.set_context(context);
        if !analysis.update(events) {
            resident.guest = Some(analysis);
            resident.stopped = Some("the resident view refused its context update".into());
            return;
        }
        self.extension_ticket = self.extension_ticket.wrapping_add(1);
        self.extension_run = Some(ExtensionRun {
            ticket: self.extension_ticket,
            manifest: resident.manifest.clone(),
            revision,
            source: None,
            resident: Some(ResidentRun {
                view: resident.view.clone(),
                context,
                opening: false,
            }),
            screen: false,
            analysis,
            requests: Requests::default(),
        });
    }

    pub(super) fn close_resident_extension(&mut self) {
        self.extension_resident = None;
    }

    #[cfg(test)]
    pub(super) fn resident_context_views(&self) -> (Option<ViewSize>, Option<ViewSize>) {
        (
            self.extension_resident
                .as_ref()
                .map(|resident| resident.context.view),
            self.extension_run
                .as_ref()
                .and_then(|run| run.resident.as_ref())
                .map(|resident| resident.context.view),
        )
    }

    pub(super) fn focus_resident_extension(&mut self, focused: bool) {
        if let Some(resident) = &mut self.extension_resident {
            resident.focused = focused;
        }
        self.schedule_resident_extension();
    }

    pub(super) fn resize_resident_extension(&mut self, size: ViewSize) {
        if self.extension_resident.is_none() || self.extension_view == size {
            return;
        }
        self.extension_view = size;
        self.schedule_resident_extension();
    }

    pub(super) fn select_resident_extension(
        &mut self,
        row: usize,
        column: usize,
    ) -> Result<(), Error> {
        let Some(resident) = &mut self.extension_resident else {
            return Err(Error::Unavailable("No resident extension view is open"));
        };
        if resident.pixels.is_some() {
            // A pixels view selects a cell: the row is y, the column is x.
            resident
                .select_cell(row, column)
                .ok_or(Error::Unavailable("The pixels view has no cells"))?;
        } else {
            let listed = resident
                .report
                .view
                .get(row)
                .ok_or(Error::Unavailable("The resident row is no longer listed"))?;
            resident.selected = row;
            resident.column = column.min(listed.text.chars().count().saturating_sub(1));
        }
        let focus_changed = !resident.focused;
        resident.focused = true;
        if focus_changed {
            self.schedule_resident_extension();
        }
        Ok(())
    }

    pub(super) fn resident_extension_action(
        &mut self,
        row: usize,
        column: usize,
        key: char,
    ) -> Result<(), Error> {
        if self.extension_run.is_some() {
            return Err(Error::Unavailable("The resident view is updating"));
        }
        if self
            .extension_results
            .as_ref()
            .is_some_and(|results| results.cells)
        {
            return Err(Error::Unavailable(
                "Decide about the proposed changes first",
            ));
        }
        let Some(resident) = &mut self.extension_resident else {
            return Err(Error::Unavailable("No resident extension view is open"));
        };
        if !key.is_ascii_graphic() {
            return Err(Error::Unavailable(
                "The resident action is no longer available",
            ));
        }
        if resident.pixels.is_some() {
            let cursor = resident
                .select_cell(row, column)
                .ok_or(Error::Unavailable("The pixels view has no cells"))?;
            resident.selected = usize::from(cursor.y);
            resident.column = usize::from(cursor.x);
        } else {
            if row >= resident.report.view.len() {
                return Err(Error::Unavailable(
                    "The resident action is no longer available",
                ));
            }
            resident.selected = row;
            resident.column = column.min(
                resident.report.view[row]
                    .text
                    .chars()
                    .count()
                    .saturating_sub(1),
            );
        }
        resident.focused = true;
        let mut context = plugin_context(
            &self.editor,
            resident.context.sequence.saturating_add(1),
            abi2::FOCUS_RESIDENT_VIEW,
            self.extension_view,
        );
        context.view_row = resident.selected as u32;
        context.view_column = resident.column as u32;
        context.action = i64::from(u32::from(key));
        self.begin_resident_update(abi2::EVENT_ACTION, context);
        Ok(())
    }

    pub(super) fn open_resident_extension_row(
        &mut self,
        row: usize,
        column: usize,
    ) -> Result<(), Error> {
        let Some(resident) = &mut self.extension_resident else {
            return Err(Error::Unavailable("No resident extension view is open"));
        };
        if resident.pixels.is_some() {
            return self.open_cell(row, column);
        }
        let listed = resident
            .report
            .view
            .get(row)
            .ok_or(Error::Unavailable("The resident row is no longer listed"))?;
        let linked = listed
            .parts
            .iter()
            .find(|part| column >= part.start && column < part.start + part.len)
            .map(|part| part.link)
            .or(listed.link)
            .ok_or(Error::Unavailable("This resident row has no address"))?;
        let target = resident
            .base
            .get()
            .checked_add(linked.0)
            .map(FileOffset::new)
            .ok_or(Error::Unavailable("The resident row lies beyond the file"))?;
        resident.selected = row;
        resident.column = column;
        resident.focused = false;
        self.capture_viewport();
        self.dispatch(Command::GotoFileTarget(target))?;
        self.status = format!("Resident extension row at {:016X}", target.get());
        Ok(())
    }

    pub(super) fn extension_run_frame(&self) -> Option<ExtensionRunFrame> {
        self.extension_run.as_ref().map(|run| {
            let wanted = run.analysis.wanted();
            ExtensionRunFrame {
                state: run.requests.state(wanted),
                ticket: run.ticket,
                name: run.manifest.name.clone(),
                request: run.requests.frame(wanted),
            }
        })
    }

    /// What the module behind the open results derived from its input.
    pub(crate) fn extension_output(&self, ticket: u32) -> Option<&[u8]> {
        self.extension_results
            .as_ref()
            .filter(|results| results.ticket == ticket)
            .and_then(|results| results.derived.as_deref())
            .or_else(|| self.screen_output(ticket))
    }

    pub(super) fn extension_results_frame(&self) -> Option<ExtensionResultsFrame> {
        self.extension_results.as_ref().map(|results| {
            let finding_actions = self.finding_actions(results);
            ExtensionResultsFrame {
                selected: results.return_row,
                ticket: results.ticket,
                name: results.manifest.name.clone(),
                summary: results.message.clone().unwrap_or_else(|| {
                    format!(
                        "{}: {} findings",
                        results.manifest.name,
                        results.findings.len()
                    )
                }),
                rows: results
                    .findings
                    .iter()
                    .map(|finding| ExtensionFindingFrame {
                        offset: format!("{:08X}", results.base.get() + finding.offset),
                        length: format!("{:X}", finding.len),
                        label: finding.listed(),
                        color: finding.color.map(MarkColor::name),
                    })
                    .collect(),
                view: extension_view_frames(results.base, &results.view),
                interactive: results.guest.is_some(),
                directory: results.guest.is_some()
                    && results.findings.is_empty()
                    && hiewbie_plugin::document_directory(&results.manifest, &results.view),
                actions: results.actions(&self.argument_frames(&results.manifest)),
                sized: results.guest.is_some() && results.manifest.view,
                live: results.live,
                earlier: results.earlier,
                problem: results.problem.clone(),
                marked: finding_actions.marked,
                kept: finding_actions.kept,
                mark_available: finding_actions.can_mark,
                keep_available: finding_actions.can_keep,
                output: results.derived.as_ref().zip(results.manifest.output).map(
                    |(derived, kind)| ExtensionOutputFrame {
                        kind: kind.name(),
                        length: derived.len(),
                    },
                ),
                proposal: results
                    .proposal
                    .as_ref()
                    .map(|proposal| ExtensionProposalFrame {
                        changes: proposal.summary(),
                        movement: proposal.movement(),
                        preview: proposal.preview(PREVIEW_BYTES),
                    }),
            }
        })
    }

    pub(super) fn resident_extension_frame(&self) -> Option<ResidentExtensionFrame> {
        self.extension_resident.as_ref().map(|resident| {
            let kind = resident.view.kind.name();
            ResidentExtensionFrame {
                id: resident.view.full_id(&resident.manifest.id),
                name: resident.view.name.clone(),
                kind,
                summary: resident
                    .report
                    .message
                    .clone()
                    .unwrap_or_else(|| format!("{} rows", resident.report.view.len())),
                view: extension_view_frames(resident.base, &resident.report.view),
                selected: resident.selected,
                column: resident.column,
                focused: resident.focused,
                stopped: resident.stopped.clone(),
                pixels: resident.pixels.as_ref().and_then(|state| {
                    resident
                        .report
                        .pixels
                        .as_ref()
                        .map(|grid| PixelFrame::new(grid, state.cursor))
                }),
            }
        })
    }
}
