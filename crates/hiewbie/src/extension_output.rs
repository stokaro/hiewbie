//! Run one WebAssembly extension on a file and print its report. Nothing here
//! asks a question: a proposed edit leaves the process only as a new file, and
//! only when the user saved that decision in the editor.

use std::io::{self, IsTerminal, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::UNIX_EPOCH;

use hiewbie::file::{self, FileSource, SaveError, SaveJob};
use hiewbie_core::annotations::MarkColor;
use hiewbie_core::extensions::{
    AnalysisManifest, ArgumentKind, Artifact, Decision, Descriptor, Grants, Input, Permission,
    ProposedEdit, RowCommand,
};
use hiewbie_core::formats::FileRange;
use hiewbie_core::{Command, Document, Editor, FileOffset, ViewMode};
use hiewbie_plugin::{Given, MAX_PROGRESS_CHARS, Plugin, Report, ViewSize};
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::extension_program::program_name;
use crate::extension_run::{self, Choice, Outside, PendingRun, RunSource};
use crate::settings::extension_data;
use crate::settings::extension_grants;
use crate::terminal::escaped_text;

pub(crate) mod contribution;

const SCHEMA_VERSION: u32 = 1;
const PREVIEW_BYTES: usize = 16;

/// What `--run-extension` and the options that belong to it ask for.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Request {
    pub(super) manifest: PathBuf,
    /// An explicitly named analyzer for the unique selected member.
    pub(super) child: Option<PathBuf>,
    /// The range a module with `input=block` analyzes.
    pub(super) block: Option<Range<FileOffset>>,
    /// Where to write the file with the proposed edit applied.
    pub(super) copy: Option<PathBuf>,
    /// Where to write what the module derives from its input.
    pub(super) output: Option<PathBuf>,
    /// Add that to the end of the file instead of creating one.
    pub(super) append: bool,
    /// Argument IDs with the text given for them. The others keep the
    /// defaults of the manifest.
    pub(super) arguments: Vec<(String, String)>,
    /// Extension files that provide the services it uses.
    pub(super) services: Vec<PathBuf>,
    /// Servers and programs of the manifest that it can use in this run.
    pub(super) allowed: Vec<String>,
    pub(super) json: bool,
    /// `--bank SLOT:BANK`: banks of the module's own address map.
    pub(super) banks: Vec<(usize, usize)>,
    /// `--contribution` with its options: run a contribution point of
    /// ADR 0015 instead of the module's analysis.
    pub(super) contribution: Option<contribution::Contribution>,
}

/// Keep one line of a terminal for what a long run says. Redirected errors
/// stay free of it.
fn show_progress(text: &str) {
    let mut errors = io::stderr();
    if errors.is_terminal() {
        // The report matters more than a line that could not be shown.
        let _ = write!(errors, "\r{text:<MAX_PROGRESS_CHARS$}\r");
    }
}

fn load_service(path: &Path) -> Result<Plugin, String> {
    let bytes = extension_run::read_artifact(path)?;
    let artifact = Artifact::parse(&bytes).map_err(|error| error.to_string())?;
    match artifact.descriptor {
        Descriptor::Analysis(manifest) if manifest.provides.is_some() => {
            extension_run::load_module(&bytes, &manifest)
        }
        _ => Err(format!(
            "--extension-service needs a .hxe service with a provides= declaration; {} has none",
            escaped_text(&path.to_string_lossy())
        )),
    }
}

/// The values of every argument the module asks for.
fn argument_values(
    manifest: &AnalysisManifest,
    given: &[(String, String)],
) -> Result<(Vec<String>, Vec<Vec<u8>>), String> {
    let mut texts = manifest.default_arguments();
    for (id, text) in given {
        let index = manifest
            .arguments
            .iter()
            .position(|argument| argument.id == *id)
            .ok_or_else(|| {
                format!(
                    "{} has no argument named {}",
                    manifest.name,
                    escaped_text(id)
                )
            })?;
        texts[index].clone_from(text);
    }
    let mut read_file = |_, path: &str, limit| extension_run::read_argument_file(path, limit);
    let values = manifest.argument_values(&texts, &mut read_file);
    let values = values.map_err(|(index, error)| {
        format!(
            "{error}; give it with --extension-argument {}=VALUE",
            manifest.arguments[index].id
        )
    })?;
    Ok((texts, values))
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Approval {
    Required,
    Allowed,
    Denied,
}

impl Approval {
    /// The saved decision for this exact module. Session decisions belong to
    /// an open editor and do not count here.
    fn of(manifest: &AnalysisManifest, decisions: Option<&Path>) -> Result<Self, String> {
        let decision = saved_decisions(decisions)?.decision(manifest, Permission::Edits);
        Ok(match decision {
            None => Self::Required,
            Some(Decision::Allow) => Self::Allowed,
            Some(Decision::Deny) => Self::Denied,
        })
    }

    fn check(self, manifest: &AnalysisManifest) -> Result<(), String> {
        match self {
            Self::Allowed => Ok(()),
            Self::Required => Err(format!(
                "approval required: run {} in the editor and save the Always decision for its edits first",
                manifest.name
            )),
            Self::Denied => Err(format!(
                "edit denied: a saved decision discards the edits of {}. Forget it in the extension catalog to be asked again",
                manifest.name
            )),
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::Required => "approval required",
            Self::Allowed => "allowed by a saved decision",
            Self::Denied => "denied by a saved decision",
        }
    }
}

fn saved_decisions(path: Option<&Path>) -> Result<Grants, String> {
    let mut grants = Grants::default();
    if let Some(path) = path {
        grants
            .restore(&extension_grants::read(path)?)
            .map_err(|error| error.to_string())?;
    }
    Ok(grants)
}

/// Let the run use the servers and programs that the command line or a saved
/// decision allows. Nobody is asked about the others.
fn allow_outside(
    outside: &mut Outside,
    manifest: &AnalysisManifest,
    allowed: &[String],
    decisions: Option<&Path>,
) -> Result<(), String> {
    for name in allowed {
        let mut known = manifest.origins.contains(name);
        if known {
            outside.requests.decide(name, Choice::Run(Decision::Allow));
        }
        for command in &manifest.programs {
            if program_name(command) == name {
                outside.programs.allow(command);
                known = true;
            }
        }
        if !known {
            let programs = manifest.programs.iter().map(|one| program_name(one));
            let mut names: Vec<&str> = manifest.origins.iter().map(String::as_str).collect();
            names.extend(programs);
            names.dedup();
            return Err(format!(
                "--extension-allow needs a server or a program of the manifest; {} names {}",
                manifest.name,
                if names.is_empty() {
                    "none".into()
                } else {
                    names.join(", ")
                }
            ));
        }
    }
    if manifest.asks_during_run() {
        outside.remember(manifest, &saved_decisions(decisions)?);
        outside.never_ask("allow it with --extension-allow or a saved decision");
    }
    Ok(())
}

pub(super) fn run(
    editor: &mut Editor<FileSource>,
    request: &Request,
    decisions: Option<&Path>,
    data: Option<&Path>,
    output: &mut impl Write,
) -> Result<(), String> {
    let bytes = extension_run::read_artifact(&request.manifest)?;
    let artifact = Artifact::parse(&bytes).map_err(|error| error.to_string())?;
    let manifest = match artifact.descriptor {
        Descriptor::Analysis(manifest) => manifest,
        Descriptor::Operation(_) | Descriptor::Keys(_) => {
            return Err(
                "this .hxe contains data only; --run-extension runs executable plugins".into(),
            );
        }
    };
    let member_run = request.child.is_some() || editor.member_origin().is_some();
    if member_run
        && (manifest.input != Input::Document
            || manifest.edits.is_some()
            || !manifest.programs.is_empty()
            || !manifest.origins.is_empty()
            || manifest
                .arguments
                .iter()
                .any(|arg| matches!(arg.kind, ArgumentKind::File | ArgumentKind::LargeFile))
            || manifest.storage)
    {
        return Err("--extension-child needs two offline, read-only document plugins".into());
    }
    if request.copy.is_some() {
        if manifest.edits.is_none() {
            return Err(format!(
                "--extension-copy needs a module that declares capability=edit or capability=resize; {} does not",
                manifest.name
            ));
        }
        Approval::of(&manifest, decisions)?.check(&manifest)?;
    }
    if request.output.is_some() && manifest.output.is_none() {
        return Err(format!(
            "{} needs a module that declares output=text or output=bytes; {} does not",
            if request.append {
                "--extension-append"
            } else {
                "--extension-output"
            },
            manifest.name
        ));
    }
    let (texts, arguments) = argument_values(&manifest, &request.arguments)?;
    let given = ArgumentRow::all(&manifest, &texts, &arguments);
    select_input(editor, &manifest, request.block.as_ref())?;
    if manifest.names && !member_run {
        load_names(editor)?;
    }
    let plugin = Arc::new(extension_run::load_module(&bytes, &manifest)?);
    if !request.banks.is_empty() {
        contribution::select_banks(editor, &manifest, &plugin, &request.banks)?;
    }
    let services = request
        .services
        .iter()
        .map(|path| load_service(path))
        .collect::<Result<Vec<_>, _>>()?;
    hiewbie_plugin::services(&manifest, services.iter())
        .map_err(|error| format!("{error}; give its .hxe file with --extension-service"))?;
    let mut run = PendingRun::prepare(
        editor,
        &manifest,
        &plugin,
        services.iter(),
        Given {
            arguments,
            view: ViewSize::default(),
            ..Given::default()
        },
        data,
        None,
    )?;
    allow_outside(&mut run.outside, &manifest, &request.allowed, decisions)?;
    let report = run.run(editor, &AtomicBool::new(false), &mut |news| {
        // What the module shows early is part of its report.
        if let Some(text) = news.progress {
            show_progress(&text);
        }
    });
    if manifest.long {
        show_progress("");
    }
    let mut report = report
        .map_err(|error| error.to_string())?
        .ok_or("the extension waits for a decision")?;
    if let Some(kept) = report.stored.take() {
        extension_data::write(data, &manifest, &kept)?;
    }
    let PendingRun {
        revision, source, ..
    } = run;
    if let Some(path) = &request.child {
        let mut members = report
            .view
            .iter()
            .filter_map(|row| match (row.link, row.command) {
                (Some((offset, len)), Some(RowCommand::Member(view))) => Some((
                    FileRange {
                        offset: FileOffset::new(offset),
                        len,
                    },
                    view,
                )),
                _ => None,
            });
        let Some((source, view)) = members.next() else {
            return Err(format!(
                "No member selected. {}",
                escaped_text(report.message.as_deref().unwrap_or_default())
            ));
        };
        if members.next().is_some() {
            return Err("Select exactly one member before running --extension-child".into());
        }
        let mut child = editor
            .open_extension_member(&revision, source, view, report.derived.as_deref(), || false)
            .map_err(|error| error.to_string())?
            .with_hiew_x86_decode();
        child.refresh_analysis();
        let next = Request {
            manifest: path.clone(),
            json: request.json,
            ..Default::default()
        };
        return self::run(&mut child, &next, None, None, output);
    }
    let RunSource { base, input, .. } = source.ok_or("the extension run lost its input")?;
    let input_len = match manifest.input {
        Input::Document => editor.document().len(),
        Input::Block | Input::Window | Input::Request => input.len() as u64,
    };
    let proposal = match report.edited.take() {
        Some(edited) => ProposedEdit::new(editor.document_mut(), base, revision, input, edited)
            .map_err(|error| error.to_string())?,
        None => None,
    };
    let edit = match (&proposal, &request.copy) {
        (None, None) => None,
        (None, Some(_)) => return Err("the extension proposed no change; no copy written".into()),
        (Some(proposal), copy) => {
            // The decision can change while the module runs.
            let approval = Approval::of(&manifest, decisions)?;
            if let Some(path) = copy {
                approval.check(&manifest)?;
                editor
                    .apply_extension_edit(proposal)
                    .map_err(|error| error.to_string())?;
                write_copy(editor.document_mut(), path)
                    .map_err(|error| format!("cannot write the copy: {error}"))?;
            }
            Some(EditRow::new(proposal, approval, copy.is_some()))
        }
    };
    // The user named the file, so this needs no saved decision.
    let derived = match (report.derived.take().zip(manifest.output), &request.output) {
        (None, None) => None,
        (None, Some(_)) => return Err("the extension derived no output; no file written".into()),
        (Some((bytes, kind)), path) => {
            if let Some(path) = path {
                let write = if request.append {
                    file::append_to_file
                } else {
                    file::write_new_file
                };
                write(editor.document().source(), path, &bytes)
                    .map_err(|error| format!("cannot write the extension output: {error}"))?;
            }
            Some(DerivedRow {
                kind: kind.name(),
                length: bytes.len(),
                written: path.is_some(),
            })
        }
    };
    let document = DocumentRow::new(editor.document());
    let mut result = Output::new(
        &manifest,
        given,
        document,
        (base, input_len),
        &report,
        edit,
        derived,
    );
    result.member = editor.member_origin().map(|origin| MemberRow {
        source: RangeRow::new(origin.source.offset.get(), origin.source.len),
        offsets: if origin.view.logical() {
            "logical"
        } else {
            "slice"
        },
        read_only: editor.is_read_only(),
    });
    let written = if request.json {
        serde_json::to_writer_pretty(&mut *output, &result)
            .map_err(io::Error::from)
            .and_then(|()| writeln!(output))
    } else {
        result.write(output)
    };
    match written {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            Err(format!("cannot print the extension report: {error}"))
        }
        _ => Ok(()),
    }
}

/// Mark the requested block. The other inputs start from the cursor that the
/// position options already set.
fn select_input(
    editor: &mut Editor<FileSource>,
    manifest: &AnalysisManifest,
    block: Option<&Range<FileOffset>>,
) -> Result<(), String> {
    let dispatch = |editor: &mut Editor<FileSource>, command| {
        editor
            .dispatch(command)
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    dispatch(editor, Command::SetMode(ViewMode::Hex))?;
    match (manifest.input, block) {
        (Input::Block, None) => Err(format!(
            "{} analyzes a block; select it with --extension-block START:END",
            manifest.name
        )),
        (Input::Window | Input::Document | Input::Request, Some(_)) => Err(format!(
            "{} does not analyze a block; remove --extension-block",
            manifest.name
        )),
        (Input::Window | Input::Document | Input::Request, None) => Ok(()),
        (Input::Block, Some(block)) => {
            let range = FileRange {
                offset: block.start,
                len: block.end.get().saturating_sub(block.start.get()),
            };
            dispatch(editor, Command::SelectFileBlock(range))
        }
    }
}

/// The names and comments of the sidecar, which the editor loads at startup. A
/// sidecar for another revision is an error here: nobody can reconcile it, and
/// a report without names would look like a file that has none.
fn load_names(editor: &mut Editor<FileSource>) -> Result<(), String> {
    let loaded = file::annotations::load(editor.document().source(), &|| false)
        .map_err(|error| format!("cannot read the annotation sidecar: {error}"))?;
    let Some(loaded) = loaded else {
        return Ok(());
    };
    if loaded.stale {
        return Err(
            "the annotation sidecar belongs to another revision of the file; \
             reconcile it in the editor with F12 and F4 first"
                .into(),
        );
    }
    editor
        .replace_annotations(loaded.metadata.annotations)
        .map_err(|error| error.to_string())
}

fn write_copy(document: &mut Document<FileSource>, path: &Path) -> Result<(), SaveError> {
    let mut job = SaveJob::begin_copy(document, path, false)?;
    while !job.is_staged() {
        job.step(document)?;
    }
    job.commit(document).map(|_| ())
}

#[derive(Serialize)]
struct Output<'a> {
    schema_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    member: Option<MemberRow>,
    extension: ExtensionRow<'a>,
    /// The answers to the questions of the module, by their ID.
    arguments: Vec<ArgumentRow<'a>>,
    document: DocumentRow,
    input: InputRow,
    message: Option<&'a str>,
    /// Why the last request or program failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    problem: Option<&'a str>,
    findings: Vec<FindingRow<'a>>,
    view: Vec<ViewRow<'a>>,
    proposed_edit: Option<EditRow>,
    output: Option<DerivedRow>,
}

#[derive(Serialize)]
struct MemberRow {
    source: RangeRow,
    offsets: &'static str,
    read_only: bool,
}

#[derive(Serialize)]
struct ExtensionRow<'a> {
    id: &'a str,
    name: &'a str,
    version: &'a str,
    sha256: String,
}

impl<'a> ExtensionRow<'a> {
    fn new(manifest: &'a AnalysisManifest) -> Self {
        Self {
            id: &manifest.id,
            name: &manifest.name,
            version: &manifest.version,
            sha256: manifest.sha256_text(),
        }
    }

    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(
            output,
            "Extension: {} {} ({})",
            escaped_text(self.name),
            escaped_text(self.version),
            self.id
        )
    }
}

#[derive(Serialize)]
struct InputRow {
    kind: &'static str,
    #[serde(flatten)]
    range: RangeRow,
}

#[derive(Serialize)]
struct ArgumentRow<'a> {
    id: &'a str,
    value: &'a str,
    /// The content of a file, which its name does not tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
}

impl<'a> ArgumentRow<'a> {
    /// `content` is what the module got for the argument.
    fn all(manifest: &'a AnalysisManifest, texts: &'a [String], contents: &[Vec<u8>]) -> Vec<Self> {
        let arguments = manifest.arguments.iter().zip(texts).zip(contents);
        arguments
            .map(|((argument, value), content)| {
                let file = matches!(argument.kind, ArgumentKind::File | ArgumentKind::LargeFile);
                Self {
                    id: &argument.id,
                    value,
                    sha256: (file && !value.is_empty()).then(|| {
                        Sha256::digest(content)
                            .iter()
                            .map(|byte| format!("{byte:02x}"))
                            .collect()
                    }),
                }
            })
            .collect()
    }
}

/// The state of the file that every range belongs to. The run ends with an
/// error when the file changes meanwhile.
#[derive(Serialize)]
struct DocumentRow {
    length: String,
    /// Nanoseconds since 1970 as decimal text. A member of an archive has none.
    modified: Option<String>,
}

impl DocumentRow {
    fn new(document: &Document<FileSource>) -> Self {
        let source = document.source();
        let modified = (!source.is_member())
            .then(|| source.display_metadata().ok()?.0.modified().ok())
            .flatten()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        Self {
            length: document.len().to_string(),
            modified: modified.map(|time| time.as_nanos().to_string()),
        }
    }
}

/// File offsets and lengths as decimal text: a JSON number loses digits above
/// 2^53 in many readers.
#[derive(Serialize)]
struct RangeRow {
    offset: String,
    length: String,
    #[serde(skip)]
    values: (u64, u64),
}

impl RangeRow {
    fn new(offset: u64, length: u64) -> Self {
        Self {
            offset: offset.to_string(),
            length: length.to_string(),
            values: (offset, length),
        }
    }
}

impl std::fmt::Display for RangeRow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "FO {:016X}+{:X}", self.values.0, self.values.1)
    }
}

#[derive(Serialize)]
struct FindingRow<'a> {
    #[serde(flatten)]
    range: RangeRow,
    label: &'a str,
    /// The label is a name for the first byte.
    name: bool,
    color: Option<&'static str>,
    #[serde(skip)]
    listed: String,
}

/// A part of the text of a row that goes to a range of its own.
#[derive(Serialize)]
struct PartRow {
    column: usize,
    columns: usize,
    target: RangeRow,
}

#[derive(Serialize)]
struct ViewRow<'a> {
    text: &'a str,
    target: Option<RangeRow>,
    command: Option<String>,
    parts: Vec<PartRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<FieldRow<'a>>,
}

/// The parsed field of a row.
#[derive(Serialize)]
struct FieldRow<'a> {
    path: &'a str,
    #[serde(rename = "type")]
    kind: &'a str,
    value: &'a str,
}

#[derive(Serialize)]
struct DerivedRow {
    kind: &'static str,
    length: usize,
    /// Whether this run wrote the output to a file.
    written: bool,
}

#[derive(Serialize)]
struct EditRow {
    #[serde(flatten)]
    range: RangeRow,
    changed_bytes: u64,
    changed_ranges: usize,
    /// Signed decimal text; `0` for an edit in place.
    length_change: String,
    approval: Approval,
    /// Whether this run wrote the edited file.
    copied: bool,
    #[serde(skip)]
    summary: String,
    #[serde(skip)]
    preview: String,
    #[serde(skip)]
    movement: Option<String>,
}

impl EditRow {
    fn new(proposal: &ProposedEdit, approval: Approval, copied: bool) -> Self {
        let range = proposal.range();
        Self {
            range: RangeRow::new(range.offset.get(), range.len),
            changed_bytes: proposal.changed_bytes(),
            changed_ranges: proposal.ranges(),
            length_change: proposal.length_change().to_string(),
            approval,
            copied,
            summary: proposal.summary(),
            preview: proposal.preview(PREVIEW_BYTES),
            movement: proposal.movement(),
        }
    }

    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(output, "Proposed edit: {}", self.summary)?;
        writeln!(output, "  {}", self.preview)?;
        if let Some(movement) = &self.movement {
            writeln!(output, "  {movement}")?;
        }
        writeln!(
            output,
            "  {}; {}",
            self.approval.description(),
            if self.copied {
                "copy written, the input file is unchanged"
            } else {
                "not applied"
            }
        )
    }
}

impl<'a> Output<'a> {
    fn new(
        manifest: &'a AnalysisManifest,
        arguments: Vec<ArgumentRow<'a>>,
        document: DocumentRow,
        (base, input_len): (FileOffset, u64),
        report: &'a Report,
        proposed_edit: Option<EditRow>,
        output: Option<DerivedRow>,
    ) -> Self {
        // The plugin crate checked that every range lies inside the input.
        let range = |offset: u64, len: u64| RangeRow::new(base.get() + offset, len);
        Self {
            schema_version: SCHEMA_VERSION,
            member: None,
            extension: ExtensionRow::new(manifest),
            arguments,
            document,
            input: InputRow {
                kind: match manifest.input {
                    Input::Block => "block",
                    Input::Window => "window",
                    Input::Document => "document",
                    Input::Request => "request",
                },
                range: range(0, input_len),
            },
            message: report.message.as_deref(),
            problem: report.problem.as_deref(),
            findings: report
                .findings
                .iter()
                .map(|finding| FindingRow {
                    range: range(finding.offset, finding.len),
                    label: &finding.label,
                    name: finding.is_name,
                    color: finding.color.map(MarkColor::name),
                    listed: finding.listed(),
                })
                .collect(),
            view: report
                .view
                .iter()
                .map(|row| ViewRow {
                    text: &row.text,
                    target: row.link.map(|(offset, len)| range(offset, len)),
                    command: match (&row.effect, row.command) {
                        (Some(effect), _) => Some(effect.name()),
                        (None, command) => command.map(|command| command.name().into()),
                    },
                    parts: row
                        .parts
                        .iter()
                        .map(|part| PartRow {
                            column: part.start,
                            columns: part.len,
                            target: range(part.link.0, part.link.1),
                        })
                        .collect(),
                    field: row.field.as_ref().map(|field| FieldRow {
                        path: &field.path,
                        kind: &field.kind,
                        value: &field.value,
                    }),
                })
                .collect(),
            proposed_edit,
            output,
        }
    }

    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        self.extension.write(output)?;
        if let Some(member) = &self.member {
            writeln!(
                output,
                "Parent {}  {} offsets (read-only)",
                member.source, member.offsets
            )?;
        }
        writeln!(output, "Input: {} {}", self.input.kind, self.input.range)?;
        if let Some(message) = self.message {
            writeln!(output, "Message: {}", escaped_text(message))?;
        }
        if let Some(problem) = self.problem {
            writeln!(output, "Problem: {}", escaped_text(problem))?;
        }
        if !self.view.is_empty() {
            writeln!(output, "View rows ({}):", self.view.len())?;
            for row in &self.view {
                writeln!(output, "  {}", escaped_text(row.text))?;
                match (&row.target, &row.command) {
                    (Some(target), Some(command)) => {
                        writeln!(output, "    Target: {target}; {command}")?;
                    }
                    (Some(target), None) => writeln!(output, "    Target: {target}")?,
                    (None, Some(command)) => writeln!(output, "    Command: {command}")?,
                    (None, None) => {}
                }
                if let Some(field) = &row.field {
                    writeln!(
                        output,
                        "    Field: {} ({}) {}",
                        escaped_text(field.path),
                        escaped_text(field.kind),
                        escaped_text(field.value)
                    )?;
                }
            }
        }
        writeln!(output, "Findings ({}):", self.findings.len())?;
        for finding in &self.findings {
            writeln!(
                output,
                "  {} {}",
                finding.range,
                escaped_text(&finding.listed)
            )?;
        }
        if let Some(edit) = &self.proposed_edit {
            edit.write(output)?;
        }
        if let Some(derived) = &self.output {
            writeln!(
                output,
                "Output: {} bytes ({}); {}",
                derived.length,
                derived.kind,
                if derived.written {
                    "file written"
                } else {
                    "not saved, --extension-output names a file"
                }
            )?;
        }
        Ok(())
    }
}
