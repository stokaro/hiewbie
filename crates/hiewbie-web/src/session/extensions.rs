//! WebAssembly analysis extensions in the browser. The worker has no second
//! thread, so an analysis runs one fuel slice per step request and Escape
//! reaches the worker between steps. The plugin runtime, limits, report
//! validation, and edit consent are the same as in the native editor.

use std::time::Duration;

use hiewbie_core::extensions::{AnalysisManifest, Descriptor, Entry, Input, ProposedEdit};
use hiewbie_core::{ByteSource, Command, DocumentRevision, Error, FileOffset};
use hiewbie_plugin::{Access, Analysis, Finding, Plugin};
use serde::Serialize;

use super::Session;

pub(super) struct LoadedPlugin {
    id: String,
    plugin: Plugin,
}

pub(super) struct ExtensionRun {
    ticket: u32,
    name: String,
    base: FileOffset,
    revision: DocumentRevision,
    /// The bytes the guest received, kept to bind a proposed edit.
    input: Vec<u8>,
    analysis: Analysis,
}

pub(super) struct ExtensionResults {
    ticket: u32,
    name: String,
    message: Option<String>,
    base: FileOffset,
    findings: Vec<Finding>,
    /// Bytes the extension proposes, until the user applies or discards them.
    proposal: Option<ProposedEdit>,
}

/// Bytes of the first change shown before consent, as in the native editor.
const PREVIEW_BYTES: usize = 8;

#[derive(Serialize, Debug)]
pub(super) struct ExtensionEntryFrame {
    pub(super) name: String,
    pub(super) description: String,
    /// The entry needs a finished block in Hex or Decode.
    pub(super) block: bool,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionRunFrame {
    pub(super) state: &'static str,
    pub(super) ticket: u32,
    pub(super) name: String,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionResultsFrame {
    pub(super) ticket: u32,
    pub(super) name: String,
    pub(super) summary: String,
    pub(super) rows: Vec<ExtensionFindingFrame>,
    pub(super) proposal: Option<ExtensionProposalFrame>,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionProposalFrame {
    /// Changed bytes, ranges and span.
    pub(super) changes: String,
    /// The first change, before and after.
    pub(super) preview: String,
}

#[derive(Serialize, Debug)]
pub(super) struct ExtensionFindingFrame {
    pub(super) offset: String,
    pub(super) length: String,
    pub(super) label: String,
}

impl<S: ByteSource> Session<S> {
    pub(super) fn extension_entries(&self) -> Vec<ExtensionEntryFrame> {
        (0..self.extensions.len())
            .filter_map(|index| self.extensions.entry(index))
            .map(|entry| ExtensionEntryFrame {
                name: entry.name().into(),
                description: entry.description().into(),
                block: match entry {
                    Entry::Operation { .. } => true,
                    Entry::Analysis(manifest) => manifest.input == Input::Block,
                },
            })
            .collect()
    }

    /// Register a version 2 manifest with the module the user selected
    /// beside it. The manifest's SHA-256 binds the two.
    pub(crate) fn register_analysis_extension(&mut self, manifest: &[u8], module: &[u8]) {
        self.status.clear();
        self.request_failed = false;
        match self.load_analysis_extension(manifest, module) {
            Ok(()) => self.status = "Extension registered".into(),
            Err(error) => self.error(error),
        }
    }

    fn load_analysis_extension(&mut self, manifest: &[u8], module: &[u8]) -> Result<(), String> {
        if self.extension_run.is_some() {
            return Err("Wait for the running extension to finish".into());
        }
        self.editor
            .dispatch(Command::OpenExtensions)
            .map_err(|error| error.to_string())?;
        let text = std::str::from_utf8(manifest)
            .map_err(|_| "Cannot read the UTF-8 extension manifest".to_owned())?;
        let Descriptor::Analysis(manifest) =
            Descriptor::parse(text).map_err(|error| error.to_string())?
        else {
            return Err("Load a version 1 manifest without a module".into());
        };
        manifest.verify(module).map_err(|error| error.to_string())?;
        let plugin =
            Plugin::load(module).map_err(|rejection| format!("Extension module: {rejection}"))?;
        let id = manifest.id.clone();
        self.extensions
            .register_analysis(manifest)
            .map_err(|error| error.to_string())?;
        self.extension_plugins.push(LoadedPlugin { id, plugin });
        Ok(())
    }

    pub(super) fn start_extension(&mut self, manifest: &AnalysisManifest) -> Result<(), Error> {
        if self.extension_run.is_some() {
            return Err(Error::Analysis("An extension is already running".into()));
        }
        let plugin = self
            .extension_plugins
            .iter()
            .find(|loaded| loaded.id == manifest.id)
            .ok_or_else(|| Error::Analysis("Extension module is no longer loaded".into()))?;
        let (base, input) = self.editor.extension_input(manifest.input)?;
        let revision = self.editor.document().revision()?;
        let access = if manifest.edits {
            Access::Edit
        } else {
            Access::Read
        };
        let analysis = plugin
            .plugin
            .start(&input, access)
            .map_err(|rejection| Error::Analysis(format!("Extension: {rejection}")))?;
        self.extension_ticket = self.extension_ticket.wrapping_add(1);
        self.extension_results = None;
        self.extension_run = Some(ExtensionRun {
            ticket: self.extension_ticket,
            name: manifest.name.clone(),
            base,
            revision,
            input,
            analysis,
        });
        self.status = format!("Running {} · Esc cancels", manifest.name);
        Ok(())
    }

    /// Run one fuel slice. `elapsed_ms` is the worker's time since the run
    /// started; the runtime enforces its deadline with it.
    pub(super) fn step_extension(&mut self, ticket: u32, elapsed_ms: u32) -> Result<(), Error> {
        let run = self
            .extension_run
            .as_mut()
            .filter(|run| run.ticket == ticket)
            .ok_or(Error::Unavailable("Run the extension again"))?;
        let Some(result) = run
            .analysis
            .step(Duration::from_millis(u64::from(elapsed_ms)))
        else {
            self.status = format!("Running {} · Esc cancels", run.name);
            return Ok(());
        };
        let Some(run) = self.extension_run.take() else {
            return Ok(());
        };
        let report =
            result.map_err(|rejection| Error::Analysis(format!("Extension: {rejection}")))?;
        self.status.clear();
        let proposal = match report.edited {
            Some(_) if let Some(reason) = self.editor.extension_edit_blocker() => {
                self.status = format!("Proposed changes discarded: {reason}");
                None
            }
            Some(edited) => ProposedEdit::new(run.base, run.revision, run.input, edited)?,
            None => None,
        };
        self.extension_results = Some(ExtensionResults {
            ticket: run.ticket,
            name: run.name,
            message: report.message,
            base: run.base,
            findings: report.findings,
            proposal,
        });
        Ok(())
    }

    /// Stage the proposal the user reviewed as one undoable overwrite. A
    /// failure drops the proposal and keeps the findings.
    pub(super) fn apply_extension_edit(&mut self, ticket: u32) -> Result<(), Error> {
        let proposal = self
            .extension_results
            .as_mut()
            .filter(|results| results.ticket == ticket)
            .and_then(|results| results.proposal.take())
            .ok_or(Error::Unavailable("Run the extension again"))?;
        self.capture_viewport();
        self.editor.apply_extension_edit(&proposal)?;
        self.extension_results = None;
        self.low_nibble = false;
        self.ascii_input = false;
        self.status = format!(
            "Staged {} changed bytes · F9 saves the browser session · Undo reverts",
            proposal.changed_bytes()
        );
        Ok(())
    }

    pub(super) fn discard_extension_edit(&mut self, ticket: u32) -> Result<(), Error> {
        self.extension_results
            .as_mut()
            .filter(|results| results.ticket == ticket)
            .and_then(|results| results.proposal.take())
            .ok_or(Error::Unavailable("Run the extension again"))?;
        self.status = "Changes discarded; the document is unchanged".into();
        Ok(())
    }

    pub(crate) fn extension_running(&self, ticket: u32) -> bool {
        self.extension_run
            .as_ref()
            .is_some_and(|run| run.ticket == ticket)
    }

    pub(super) fn cancel_extension(&mut self) {
        if self.extension_run.take().is_some() {
            self.status = "Extension canceled; the document is unchanged".into();
        }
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

    pub(super) fn close_extension_results(&mut self) {
        self.extension_results = None;
    }

    pub(super) fn extension_run_frame(&self) -> Option<ExtensionRunFrame> {
        self.extension_run.as_ref().map(|run| ExtensionRunFrame {
            state: "scanning",
            ticket: run.ticket,
            name: run.name.clone(),
        })
    }

    pub(super) fn extension_results_frame(&self) -> Option<ExtensionResultsFrame> {
        self.extension_results
            .as_ref()
            .map(|results| ExtensionResultsFrame {
                ticket: results.ticket,
                name: results.name.clone(),
                summary: results.message.clone().unwrap_or_else(|| {
                    format!("{}: {} findings", results.name, results.findings.len())
                }),
                rows: results
                    .findings
                    .iter()
                    .map(|finding| ExtensionFindingFrame {
                        offset: format!("{:08X}", results.base.get() + finding.offset),
                        length: format!("{:X}", finding.len),
                        label: finding.label.clone(),
                    })
                    .collect(),
                proposal: results
                    .proposal
                    .as_ref()
                    .map(|proposal| ExtensionProposalFrame {
                        changes: proposal.summary(),
                        preview: proposal.preview(PREVIEW_BYTES),
                    }),
            })
    }
}
