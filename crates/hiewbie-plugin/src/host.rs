//! What both frontends do with an editor and an analysis module.

use std::fmt;
use std::time::Duration;

use hiewbie_core::extensions::{
    AnalysisManifest, EditCapability, Input, ResidentViewKind, Service,
};
use hiewbie_core::formats::FileRange;
use hiewbie_core::{
    ByteSource, DocumentRevision, Editor, Error, ExtensionMark, FileOffset, ViewMode,
};

use crate::{
    Access, Analysis, ContextSnapshot, DocumentInfo, Finding, Plugin, Rejection, ViewSize, abi2,
};

/// An analysis started on the input its manifest asks for.
pub struct Started {
    pub analysis: Analysis,
    /// The document state a module with `input=document` may read.
    pub revision: DocumentRevision,
    /// Where the input starts. Findings are relative to it.
    pub base: FileOffset,
    /// The bytes the guest received; none for `input=document`.
    pub input: Vec<u8>,
}

#[derive(Debug)]
pub enum StartError {
    /// The editor has no such input now, for example no marked block.
    Input(Error),
    Plugin(Rejection),
}

impl fmt::Display for StartError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(error) => error.fmt(formatter),
            Self::Plugin(rejection) => write!(formatter, "Extension: {rejection}"),
        }
    }
}

impl std::error::Error for StartError {}

/// What a run gets besides its input.
#[derive(Clone, Default)]
pub struct Given {
    /// The private data the host keeps for the extension; empty without any.
    pub state: Vec<u8>,
    /// One value for each argument in the manifest.
    pub arguments: Vec<Vec<u8>>,
    /// One module for each service in the manifest; see [`services`].
    pub services: Vec<Plugin>,
    /// How much of a view the frontend shows now.
    pub view: ViewSize,
    /// Full contributed command or resident-view identity for ABI 2.
    pub invocation: String,
    /// Exact invocation snapshot. Without one, [`start`] captures the editor
    /// state with sequence zero and editor focus.
    pub context: Option<ContextSnapshot>,
    /// Show this page of the module's format view instead of running its
    /// analysis: 0 for the header that F8 opens.
    pub page: Option<u16>,
}

/// Capture the ABI 2 fields that are shared by native and browser frontends.
#[must_use]
pub fn context<S: ByteSource>(
    editor: &Editor<S>,
    sequence: u64,
    focus: i64,
    view: ViewSize,
) -> ContextSnapshot {
    let selection = editor.block_selection().and_then(|block| {
        (!block.is_marking && block.range.len > 0).then(|| {
            let start = block.range.offset.get();
            (start, start + block.range.len - 1)
        })
    });
    ContextSnapshot {
        sequence,
        revision: editor.document().generation(),
        document: DocumentInfo {
            len: editor.document().len(),
            cursor: editor.cursor().get(),
        },
        selection,
        mode: match editor.mode() {
            ViewMode::Hex => abi2::MODE_HEX,
            ViewMode::Text => abi2::MODE_TEXT,
            ViewMode::Code => abi2::MODE_CODE,
        },
        focus,
        view,
        view_row: 0,
        view_column: 0,
        action: -1,
    }
}

/// Find the modules for the services a manifest uses among the loaded ones.
pub fn services<'a>(
    manifest: &AnalysisManifest,
    loaded: impl Iterator<Item = &'a Plugin> + Clone,
) -> Result<Vec<Plugin>, String> {
    let find = |wanted: &Service| {
        let mut other = None;
        for plugin in loaded.clone() {
            match plugin.provides() {
                Some(service) if service == wanted => return Ok(plugin.clone()),
                Some(service) if service.name == wanted.name => other = Some(service.version),
                _ => {}
            }
        }
        Err(match other {
            Some(version) => {
                format!(
                    "{} needs {wanted}; version {version} is loaded",
                    manifest.name
                )
            }
            None => format!("Load an extension that provides {wanted}"),
        })
    };
    manifest.uses.iter().map(find).collect()
}

/// Read the input a manifest asks for and start its module on it.
pub fn start<S: ByteSource>(
    plugin: &Plugin,
    manifest: &AnalysisManifest,
    editor: &mut Editor<S>,
    mut given: Given,
) -> Result<Started, StartError> {
    if given.page.is_some() {
        // The arguments of the manifest belong to the commands. A screen asks
        // for its own values.
        given.arguments = vec![Vec::new(); manifest.arguments.len()];
    }
    if given.arguments.len() != manifest.arguments.len() {
        return Err(StartError::Input(Error::Analysis(
            "Extension: enter its values first".into(),
        )));
    }
    if given.services.len() != manifest.uses.len() {
        return Err(StartError::Input(Error::Analysis(
            "Extension: load the services it uses first".into(),
        )));
    }
    let (base, input) = editor
        .extension_input(manifest.input)
        .map_err(StartError::Input)?;
    let revision = editor.document().revision().map_err(StartError::Input)?;
    let access = if manifest.edits == Some(EditCapability::Overwrite) {
        Access::Edit
    } else {
        Access::Read
    };
    let analysis = match manifest.input {
        Input::Document => plugin.start_document(DocumentInfo {
            len: editor.document().len(),
            cursor: editor.cursor().get(),
        }),
        Input::Block | Input::Window | Input::Request => plugin.start(&input, access),
    }
    .map_err(StartError::Plugin)?;
    let names = if manifest.names {
        editor.annotation_lines(FileRange {
            offset: base,
            len: match manifest.input {
                Input::Document => editor.document().len(),
                Input::Block | Input::Window | Input::Request => input.len() as u64,
            },
        })
    } else {
        String::new()
    };
    let image = if manifest.image {
        editor.image_lines(base)
    } else {
        String::new()
    };
    let context = given
        .context
        .unwrap_or_else(|| context(editor, 0, abi2::FOCUS_EDITOR, given.view));
    let draws_pixels = manifest
        .integration
        .iter()
        .flat_map(|integration| &integration.views)
        .any(|view| {
            view.kind == ResidentViewKind::Pixels && view.full_id(&manifest.id) == given.invocation
        });
    let mut analysis = analysis
        .with_state(given.state)
        .with_arguments(given.arguments)
        .with_services(given.services)
        .with_names(names)
        .with_image(image)
        .with_invocation(given.invocation);
    analysis.set_context(context);
    if let Some(page) = given.page
        && !analysis.with_page(page)
    {
        return Err(StartError::Plugin(Rejection::Manifest(
            "the module has no format view",
        )));
    }
    analysis.set_banks(&editor.selected_banks(&manifest.id));
    if draws_pixels && !analysis.with_pixels() {
        return Err(StartError::Plugin(Rejection::Manifest(
            "a pixels view needs contributes=pixels@1",
        )));
    }
    Ok(Started {
        analysis,
        revision,
        base,
        input,
    })
}

/// The findings of a report as marks for the views.
pub fn marks(base: FileOffset, findings: &[Finding]) -> Vec<ExtensionMark> {
    findings
        .iter()
        .map(|finding| ExtensionMark {
            range: FileRange {
                // The editor refuses a mark outside the file.
                offset: FileOffset::new(base.get().saturating_add(finding.offset)),
                len: finding.len,
            },
            label: finding.label.clone(),
            is_name: finding.is_name,
            color: finding.color,
        })
        .collect()
}

/// Runs one extension again whenever the cursor or the document changes, and
/// shows its findings in the views. The caller steps it while it has no other
/// work, so a newer position replaces a run that has not finished.
pub struct Follower {
    manifest: AnalysisManifest,
    /// The state the visible marks describe.
    shown: Option<(DocumentRevision, FileOffset)>,
    run: Option<Run>,
}

struct Run {
    started: Started,
    cursor: FileOffset,
    spent: Duration,
}

#[derive(Debug, Eq, PartialEq)]
pub enum FollowStep {
    /// Nothing to do until the cursor or the document changes.
    Idle,
    /// The run needs more steps.
    Running,
    /// The marks changed; draw the view again.
    Changed,
    /// The run failed. The caller stops following and says why.
    Failed(String),
}

impl Follower {
    /// Modules whose result needs an answer or a marked block cannot follow.
    pub fn supports(manifest: &AnalysisManifest) -> bool {
        Self::refusal(manifest).is_none()
    }

    fn refusal(manifest: &AnalysisManifest) -> Option<&'static str> {
        if manifest.edits.is_some() {
            Some("An extension that proposes edits cannot follow the cursor")
        } else if manifest.input == Input::Block {
            Some("An extension that analyzes a block cannot follow the cursor")
        } else if manifest.input == Input::Request {
            Some("This extension only works for other extensions")
        } else if manifest.storage {
            // Each move would write to the disk.
            Some("An extension that keeps private data cannot follow the cursor")
        } else if !manifest.arguments.is_empty() {
            Some("An extension that asks for values cannot follow the cursor")
        } else if manifest.asks_during_run() {
            Some("An extension that asks before it goes on cannot follow the cursor")
        } else if manifest.long {
            // Each move starts the analysis again.
            Some("An extension that takes minutes cannot follow the cursor")
        } else {
            None
        }
    }

    pub fn new(manifest: AnalysisManifest) -> Result<Self, &'static str> {
        if let Some(reason) = Self::refusal(&manifest) {
            return Err(reason);
        }
        Ok(Self {
            manifest,
            shown: None,
            run: None,
        })
    }

    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    pub fn name(&self) -> &str {
        &self.manifest.name
    }

    /// Whether [`Self::step`] has work in the editor's current state.
    pub fn is_pending<S: ByteSource>(&self, editor: &Editor<S>) -> bool {
        editor.can_run_extension()
            && !self.shown.as_ref().is_some_and(|(revision, cursor)| {
                *cursor == editor.cursor() && revision.matches(editor.document())
            })
    }

    /// Charge the time of the last step to the deadline of its run. Only time
    /// spent in steps counts, not time the process was suspended.
    pub fn add_time(&mut self, time: Duration) {
        if let Some(run) = &mut self.run {
            run.spent = run.spent.saturating_add(time);
        }
    }

    /// Run about one fuel slice of the analysis for the current position.
    /// `loaded` has the modules that may provide a service it uses.
    pub fn step<'a, S: ByteSource>(
        &mut self,
        plugin: &Plugin,
        loaded: impl Iterator<Item = &'a Plugin> + Clone,
        editor: &mut Editor<S>,
    ) -> FollowStep {
        if !self.is_pending(editor) {
            self.run = None;
            return FollowStep::Idle;
        }
        let cursor = editor.cursor();
        self.run = self
            .run
            .take()
            .filter(|run| run.cursor == cursor && run.started.revision.matches(editor.document()));
        // Also between the steps of a run: unloading a service ends it.
        let services = match services(&self.manifest, loaded) {
            Ok(services) => services,
            Err(reason) => return FollowStep::Failed(reason),
        };
        let given = Given {
            services,
            ..Given::default()
        };
        let run = match &mut self.run {
            Some(run) => run,
            None => match start(plugin, &self.manifest, editor, given) {
                Ok(started) => self.run.insert(Run {
                    started,
                    cursor,
                    spent: Duration::ZERO,
                }),
                // There is nothing to analyze here, such as at the end of the
                // file. The next position can have an input again.
                Err(StartError::Input(_)) => return self.show(editor, cursor, Vec::new()),
                Err(StartError::Plugin(rejection)) => {
                    return FollowStep::Failed(rejection.to_string());
                }
            },
        };
        let revision = &run.started.revision;
        let result = run.started.analysis.step(run.spent, &mut |offset, out| {
            editor
                .read_for_extension(revision, FileOffset::new(offset), out)
                .map_err(|error| error.to_string())
        });
        match result {
            None => FollowStep::Running,
            Some(Err(rejection)) => {
                self.run = None;
                FollowStep::Failed(rejection.to_string())
            }
            Some(Ok(report)) => {
                let marks = marks(run.started.base, &report.findings);
                self.run = None;
                self.show(editor, cursor, marks)
            }
        }
    }

    fn show<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        cursor: FileOffset,
        marks: Vec<ExtensionMark>,
    ) -> FollowStep {
        let shown = editor.document().revision().and_then(|revision| {
            editor.set_followed_marks(&self.manifest.id, revision.clone(), marks)?;
            Ok((revision, cursor))
        });
        match shown {
            Ok(shown) => {
                self.shown = Some(shown);
                FollowStep::Changed
            }
            Err(error) => FollowStep::Failed(error.to_string()),
        }
    }
}
