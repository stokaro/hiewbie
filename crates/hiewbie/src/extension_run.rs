//! Loading and running WebAssembly extensions. The editor and the command
//! line share this code, so both enforce the same limits.

use std::fmt;
use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use hiewbie::file::FileSource;
use hiewbie_core::extensions::{
    AnalysisManifest, Decision, Grants, MAX_ARTIFACT_BYTES, ResidentView, file_too_large,
};
use hiewbie_core::{ByteSource, Document, DocumentRevision, Editor, FileOffset, MAX_READ_BYTES};
use hiewbie_plugin::{
    Analysis, Answer, ContextSnapshot, Exchanged, Given, Network, News, Plugin, Reader, Rejection,
    Report, Request, ViewSize, Wanted,
};

use crate::clipboard;
use crate::extension_http::Client;
use crate::extension_program::Programs;
use crate::settings::extension_data;
use crate::terminal::escaped_text;

/// Read one extension artifact. Parsing, identity and execution all use these
/// same bytes; neither a manifest nor a neighboring module is read separately.
pub(crate) fn read_artifact(path: &Path) -> Result<Vec<u8>, String> {
    if !path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("hxe"))
    {
        return Err("Select a binary .hxe extension file".into());
    }
    let source =
        FileSource::open(path).map_err(|error| escaped_text(&format!("Extension: {error}")))?;
    if source.len() > MAX_ARTIFACT_BYTES as u64 {
        return Err(format!(
            "Extension files are limited to {MAX_ARTIFACT_BYTES} bytes"
        ));
    }
    let len = source.len();
    let bytes = read_whole(source).map_err(|error| format!("Extension: {error}"))?;
    if bytes.len() as u64 != len {
        return Err("Extension file changed while it was read".into());
    }
    Ok(bytes)
}

/// The bytes of a file the user named for an argument, or the text on the
/// clipboard for `*`. Only an ordinary file counts, so a device or a pipe
/// cannot block the editor.
pub(crate) fn read_argument_file(path: &str, limit: usize) -> Result<Vec<u8>, String> {
    if path == "*" {
        return clipboard::read(limit.min(clipboard::MAX_TEXT_BYTES)).map(String::into_bytes);
    }
    // The message follows a label in one line of a dialog.
    let describe = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => "no such file".to_owned(),
        io::ErrorKind::PermissionDenied => "no permission to read it".to_owned(),
        _ => escaped_text(&error.to_string()),
    };
    let source = FileSource::open(Path::new(path)).map_err(describe)?;
    if source.len() > limit as u64 {
        return Err(file_too_large(limit));
    }
    read_whole(source)
}

/// All bytes of a file whose size was checked. One read of a document has a
/// limit, so this takes several for a larger file.
fn read_whole(source: FileSource) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0; source.len() as usize];
    let mut document = Document::new(source);
    let mut read = 0;
    for part in bytes.chunks_mut(MAX_READ_BYTES) {
        let count = document
            .read_at(FileOffset::new(read as u64), part)
            .map_err(|error| escaped_text(&error.to_string()))?;
        read += count;
        if count < part.len() {
            break;
        }
    }
    bytes.truncate(read);
    Ok(bytes)
}

/// Compile the same bytes from which the manifest and identity were read.
pub(crate) fn load_module(artifact: &[u8], manifest: &AnalysisManifest) -> Result<Plugin, String> {
    Plugin::load(artifact, manifest).map_err(|rejection| format!("Extension: {rejection}"))
}

/// What the user wants for a question about a request or a program.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Choice {
    /// Do it, and ask again for the next.
    Once,
    /// Decide for the same server or command in the whole run.
    Run(Decision),
}

/// What a run waits for until the user decides.
#[derive(Clone, Copy)]
pub(crate) enum Question<'a> {
    Request(&'a Request),
    Program {
        /// The line of the manifest.
        command: &'a str,
        /// Bytes that it gets from the module.
        input: usize,
        path: &'a Path,
        identity: &'a [u8; 32],
    },
}

/// What a run does outside of the editor, after a decision about each server
/// and program.
#[derive(Default)]
pub(crate) struct Outside {
    pub(crate) requests: Client,
    pub(crate) programs: Programs,
    /// The last answer is the output of a program.
    printed: bool,
}

impl Outside {
    /// Use the decisions that the user made for this module before. One that
    /// the user made for this run counts more.
    pub(crate) fn remember(&mut self, manifest: &AnalysisManifest, grants: &Grants) {
        self.requests.remember(manifest, grants);
        self.programs.remember(manifest, grants);
    }

    /// Refuse what has no decision for this reason instead of asking.
    pub(crate) fn never_ask(&mut self, reason: &'static str) {
        self.requests.never_ask(reason);
        self.programs.never_ask(reason);
    }
}

impl Network for Outside {
    fn poll(&mut self, wanted: Wanted<'_>, document: &mut Reader<'_>) -> Exchanged {
        match wanted {
            Wanted::Answer(request) => {
                self.printed = false;
                self.requests.poll(Some(request))
            }
            Wanted::Program(job) => {
                self.printed = true;
                self.programs.poll(job, document)
            }
            Wanted::Body if self.printed => Exchanged::Answer(Answer::Body(self.programs.output())),
            Wanted::Body => self.requests.poll(None),
        }
    }
}

/// A started guest call. The editor runs it on a worker thread.
pub(crate) struct PendingRun {
    pub(crate) analysis: Box<Analysis>,
    /// The document state a module with `input=document` may read.
    pub(crate) revision: DocumentRevision,
    /// What the analysis starts from. An event of an open view has none: its
    /// report replaces the view of the open results.
    pub(crate) source: Option<RunSource>,
    /// Resident view whose opening or context update this call completes.
    pub(crate) resident: Option<ResidentRunTarget>,
    pub(crate) outside: Outside,
    /// How long it ran, without the time it waited for the user.
    pub(crate) spent: Duration,
    /// What it showed before it stopped for a question.
    pub(crate) news: News,
}

pub(crate) struct ResidentRunTarget {
    pub(crate) view: ResidentView,
    pub(crate) context: ContextSnapshot,
    pub(crate) opening: bool,
}

pub(crate) struct RunSource {
    pub(crate) manifest: AnalysisManifest,
    pub(crate) base: FileOffset,
    pub(crate) input: Vec<u8>,
    /// What the module knows about the size of its view.
    pub(crate) view: ViewSize,
}

impl PendingRun {
    /// Read the input a manifest asks for and start its module on it, with
    /// the values the user entered and the private data it kept in `data`.
    /// `loaded` has the modules that may provide a service it uses.
    pub(crate) fn prepare<'a, S: ByteSource>(
        editor: &mut Editor<S>,
        manifest: &AnalysisManifest,
        plugin: &Plugin,
        loaded: impl Iterator<Item = &'a Plugin> + Clone,
        mut given: Given,
        data: Option<&Path>,
        resident: Option<(ResidentView, ContextSnapshot)>,
    ) -> Result<Self, String> {
        given.state = extension_data::read(data, manifest)?;
        given.services = hiewbie_plugin::services(manifest, loaded)?;
        given.context = resident.as_ref().map(|(_, context)| *context);
        let view = given.view;
        let started = hiewbie_plugin::start(plugin, manifest, editor, given)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            analysis: Box::new(started.analysis),
            revision: started.revision,
            source: Some(RunSource {
                manifest: manifest.clone(),
                base: started.base,
                input: started.input,
                view,
            }),
            resident: resident.map(|(view, context)| ResidentRunTarget {
                view,
                context,
                opening: true,
            }),
            outside: Outside::default(),
            spent: Duration::ZERO,
            news: News::default(),
        })
    }

    /// Run until the report, or until only the user can decide about what the
    /// run waits for. That is `None`, and the next call goes on from there.
    pub(crate) fn run<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        canceled: &AtomicBool,
        news: &mut dyn FnMut(News),
    ) -> Result<Option<Report>, RunError> {
        self.outside
            .programs
            .describe(editor.file_name(), editor.document().len());
        let revision = &self.revision;
        let mut document = |offset, out: &mut [u8]| {
            editor
                .read_for_extension(revision, FileOffset::new(offset), out)
                .map_err(|error| error.to_string())
        };
        self.analysis
            .run_with_news(
                canceled,
                &mut self.spent,
                news,
                &mut document,
                &mut self.outside,
            )
            .transpose()
            .map_err(RunError::Plugin)
    }

    /// Decide about what the run stopped with.
    pub(crate) fn decide(&mut self, choice: Choice) {
        match self.analysis.wanted() {
            Some(Wanted::Answer(request)) => self.outside.requests.decide(request.origin(), choice),
            Some(Wanted::Program(job)) => self.outside.programs.decide(&job.command, choice),
            Some(Wanted::Body) | None => {}
        }
    }

    /// What the run stopped with for a decision.
    pub(crate) fn question(&self) -> Option<Question<'_>> {
        match self.analysis.wanted()? {
            Wanted::Answer(request) => Some(Question::Request(request)),
            Wanted::Program(job) => {
                let found = self.outside.programs.found()?;
                Some(Question::Program {
                    command: &job.command,
                    input: job.input.len(),
                    path: &found.path,
                    identity: &found.identity,
                })
            }
            Wanted::Body => None,
        }
    }
}

#[cfg(test)]
impl PendingRun {
    /// Analyze on this thread, as the worker would.
    pub(crate) fn analyze_here<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
    ) -> Result<Option<Report>, RunError> {
        self.run(editor, &AtomicBool::new(false), &mut |_| {})
    }
}

pub(crate) enum RunError {
    Io(io::Error),
    Plugin(Rejection),
}

impl fmt::Display for RunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plugin(rejection) => {
                formatter.write_str(&escaped_text(&format!("Extension: {rejection}")))
            }
            Self::Io(error) => formatter.write_str(&escaped_text(&format!("Extension: {error}"))),
        }
    }
}
