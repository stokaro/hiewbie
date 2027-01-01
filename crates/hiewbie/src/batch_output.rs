//! `--batch`: one operation on several files, planned completely before the first write.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{self, IsTerminal as _, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use hiewbie::file::{
    FileSource, ReplacementRestriction, SaveCommit, SaveError, SaveJob, SaveStart,
    masks::FileArgument, multi_search::SourceStamp,
};
use hiewbie_core::formats::FileRange;
use hiewbie_core::patch::hex;
use hiewbie_core::{
    ByteSource, Command, CommandScript, Document, FileOffset, HexReplacement, HexReplacementScan,
    MAX_READ_BYTES, PatchPlan, PlaybackStart,
};
use ratatui::text::Span;
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::command_output::{JumpPastEnd, read_script, run_script};
use crate::terminal::escaped_text;

const SCHEMA_VERSION: u32 = 1;
/// Changes that the JSON report lists for one file, and for all of them.
const MAX_FILE_CHANGES: usize = 256;
const MAX_REPORT_CHANGES: usize = 65_536;
/// Changes that the text report lists for one file.
const TEXT_CHANGES: usize = 8;
/// Bytes that a report shows of each side of a change.
const SHOWN_BYTES: usize = 16;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Request {
    operation: OperationRequest,
    destination: Destination,
    keep_going: bool,
    json: bool,
    paths: Vec<PathBuf>,
}

#[derive(Debug, Eq, PartialEq)]
enum OperationRequest {
    Replace(Replacement),
    Script(PathBuf),
}

#[derive(Debug, Eq, PartialEq)]
struct Replacement {
    bytes: HexReplacement,
    /// The number of matches that a file has to have.
    matches: Option<usize>,
}

#[derive(Debug, Eq, PartialEq)]
enum Destination {
    /// Only say what would change.
    Plan,
    Directory(PathBuf),
    InPlace,
}

enum Operation {
    Replace(Replacement),
    Script {
        script: Box<CommandScript>,
        commands: Vec<Command>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    /// The operation changes the file, and nothing was written.
    Planned,
    Written,
    Unchanged,
    Unmatched,
    Failed,
    Canceled,
    /// The run ended before the file was written.
    NotStarted,
}

#[derive(Serialize)]
struct Report {
    schema_version: u32,
    /// Whether the run was asked to write.
    writes: bool,
    files: Vec<Entry>,
}

#[derive(Serialize)]
struct Entry {
    path: String,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    matches: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input: Option<Content>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output: Option<Content>,
    #[serde(skip_serializing_if = "Option::is_none")]
    output_path: Option<String>,
    change_count: usize,
    changes: Vec<Change>,
}

#[derive(Serialize)]
struct Content {
    size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
}

#[derive(Serialize)]
struct Change {
    offset: u64,
    removed: u64,
    inserted: u64,
    /// The first bytes of each side.
    before: String,
    after: String,
}

/// What the second pass needs to write a planned file.
struct Planned {
    stamp: SourceStamp,
    output: Option<PathBuf>,
}

/// Why a file has no result.
enum Stop {
    Failed(String),
    /// The file was written, but a step after that failed.
    Written(String),
    Canceled,
}

impl From<String> for Stop {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl From<SaveError> for Stop {
    fn from(error: SaveError) -> Self {
        match error {
            SaveError::Canceled => Self::Canceled,
            SaveError::ReplacedButRefreshFailed(_)
            | SaveError::ReplacedButRecoveryCleanupFailed(_)
            | SaveError::CopyPublishedButRefreshFailed(_) => Self::Written(error.to_string()),
            error => Self::Failed(error.to_string()),
        }
    }
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<hiewbie_core::Error> for Stop {
    fn from(error: hiewbie_core::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

impl Request {
    /// Reads the arguments after `--batch`.
    pub(super) fn parse(args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let mut args = args;
        let (mut find, mut replace, mut matches) = (None, None, None);
        let (mut script, mut directory) = (None, None);
        let (mut in_place, mut keep_going, mut json) = (false, false, false);
        let mut files = Vec::new();
        let (mut options, mut subfolders) = (true, false);
        while let Some(argument) = args.next() {
            let text = argument.to_string_lossy();
            if options && FileArgument::is_subfolder_switch(&text) {
                subfolders = true;
                continue;
            }
            if !options || !text.starts_with('-') {
                if argument.is_empty() {
                    return Err("--batch requires file names that are not empty".into());
                }
                let path = PathBuf::from(argument);
                files.push(if options {
                    FileArgument::Name { path, subfolders }
                } else {
                    FileArgument::Exact(path)
                });
                continue;
            }
            match &*text {
                "--" => options = false,
                "--in-place" => in_place = true,
                "--keep-going" => keep_going = true,
                "--json" => json = true,
                "--find" => once(&mut find, &mut args, "--find")?,
                "--replace" => once(&mut replace, &mut args, "--replace")?,
                "--matches" => once(&mut matches, &mut args, "--matches")?,
                "--script" => once(&mut script, &mut args, "--script")?,
                "--output-dir" => once(&mut directory, &mut args, "--output-dir")?,
                _ => return Err(format!("--batch does not accept {}", escaped_text(&text))),
            }
        }
        let matches = matches
            .map(|count| {
                count
                    .to_str()
                    .and_then(|count| count.parse().ok())
                    .filter(|count| *count > 0)
                    .ok_or("--matches requires a decimal count of at least 1")
            })
            .transpose()?;
        let operation = match (find, replace, script) {
            (Some(find), Some(replace), None) => OperationRequest::Replace(Replacement {
                bytes: HexReplacement::parse(
                    find.to_str().ok_or("--find requires hexadecimal bytes")?,
                    replace
                        .to_str()
                        .ok_or("--replace requires hexadecimal bytes")?,
                )
                .map_err(|error| error.to_string())?,
                matches,
            }),
            (None, None, Some(_)) if matches.is_some() => {
                return Err("--matches requires --find and --replace".into());
            }
            (None, None, Some(script)) => OperationRequest::Script(script.into()),
            _ => {
                return Err("--batch requires either --find with --replace, or --script".into());
            }
        };
        let destination = match (directory, in_place) {
            (Some(_), true) => {
                return Err("--output-dir cannot be combined with --in-place".into());
            }
            (Some(directory), false) => Destination::Directory(directory.into()),
            (None, true) => Destination::InPlace,
            (None, false) => Destination::Plan,
        };
        if files.is_empty() {
            return Err("--batch requires at least one file".into());
        }
        let paths = crate::expand_masks(files)?;
        Ok(Self {
            operation,
            destination,
            keep_going,
            json,
            paths,
        })
    }

    /// Plan every file, and then write the changed ones if the request says so.
    pub(super) fn run(self, output: &mut impl Write) -> Result<(), String> {
        let operation = match self.operation {
            OperationRequest::Replace(replacement) => Operation::Replace(replacement),
            OperationRequest::Script(path) => {
                let script = read_script(&path)?;
                Operation::Script {
                    commands: script.prepare()?,
                    script: Box::new(script),
                }
            }
        };
        if let Destination::Directory(directory) = &self.destination
            && !directory.is_dir()
        {
            return Err(format!(
                "--output-dir requires a directory that exists: {}",
                escaped_text(&directory.to_string_lossy())
            ));
        }
        let mut run = Run {
            interrupt: Interrupt::register().map_err(|error| error.to_string())?,
            operation,
            destination: self.destination,
            json: self.json,
            stamps: Vec::new(),
            names: HashSet::new(),
            listed: 0,
            progress: RefCell::new(Progress::new(self.paths.len())),
        };
        run.all(&self.paths, self.keep_going, output)
    }
}

fn once(
    value: &mut Option<OsString>,
    args: &mut impl Iterator<Item = OsString>,
    flag: &str,
) -> Result<(), String> {
    let given = args
        .next()
        .ok_or_else(|| format!("{flag} requires a value"))?;
    if value.replace(given).is_some() {
        return Err(format!("{flag} can only be used once"));
    }
    Ok(())
}

struct Run {
    operation: Operation,
    destination: Destination,
    json: bool,
    interrupt: Interrupt,
    /// The files so far, to find one that is named twice.
    stamps: Vec<(SourceStamp, PathBuf)>,
    /// The names already taken in the output directory.
    names: HashSet<OsString>,
    /// Changes in the report so far.
    listed: usize,
    progress: RefCell<Progress>,
}

impl Run {
    fn all(
        &mut self,
        paths: &[PathBuf],
        keep_going: bool,
        output: &mut impl Write,
    ) -> Result<(), String> {
        let writes = self.destination != Destination::Plan;
        let print = |error: io::Error| format!("cannot print the report: {error}");
        let mut files = Vec::with_capacity(paths.len());
        for (index, path) in paths.iter().enumerate() {
            self.progress.get_mut().file("Planning", index, path);
            let (entry, planned) = self.plan(path);
            self.progress.get_mut().clear();
            if !writes && !self.json {
                entry.write(output).map_err(print)?;
            }
            files.push((entry, planned));
        }
        let mut stopped = self.interrupt.requested()
            || (!keep_going && files.iter().any(|(entry, _)| entry.needs_attention()));
        if writes {
            for (index, (path, (entry, planned))) in paths.iter().zip(&mut files).enumerate() {
                if let Some(planned) = planned {
                    if stopped {
                        entry.status = Status::NotStarted;
                    } else {
                        self.progress.get_mut().file("Writing", index, path);
                        let written = self.write(path, planned);
                        self.progress.get_mut().clear();
                        match written {
                            Ok(()) => entry.status = Status::Written,
                            Err(stop) => {
                                entry.stop(stop);
                                stopped = !keep_going || entry.status == Status::Canceled;
                            }
                        }
                    }
                }
                if !self.json {
                    entry.write(output).map_err(print)?;
                }
            }
        }
        let files: Vec<_> = files.into_iter().map(|(entry, _)| entry).collect();
        let result = summary(&files, writes);
        if self.json {
            let report = Report {
                schema_version: SCHEMA_VERSION,
                writes,
                files,
            };
            serde_json::to_writer_pretty(&mut *output, &report)
                .map_err(io::Error::from)
                .and_then(|()| writeln!(output))
                .map_err(print)?;
        } else if let Ok(summary) = &result {
            writeln!(output, "{summary}").map_err(print)?;
        }
        output.flush().map_err(print)?;
        result.map(drop)
    }

    /// Between two parts of a long read or write.
    fn advance(&self, done: u64, total: u64) -> Result<(), Stop> {
        self.progress.borrow_mut().part(done, total);
        self.interrupt.check()
    }

    /// Run the operation in memory and describe the result.
    fn plan(&mut self, path: &Path) -> (Entry, Option<Planned>) {
        let mut entry = Entry::new(path);
        let planned = self.plan_into(path, &mut entry).unwrap_or_else(|stop| {
            entry.stop(stop);
            None
        });
        (entry, planned)
    }

    fn plan_into(&mut self, path: &Path, entry: &mut Entry) -> Result<Option<Planned>, Stop> {
        self.interrupt.check()?;
        let source = FileSource::open(path)?;
        let stamp = SourceStamp::capture(&source)?;
        if let Some((_, first)) = self.stamps.iter().find(|(seen, _)| seen.same_file(&stamp)) {
            return Err(Stop::Failed(format!(
                "the same file as {}",
                escaped_text(&first.to_string_lossy())
            )));
        }
        self.stamps.push((stamp.clone(), path.into()));
        let mut original = Document::new(source.reread()?);
        entry.input = Some(self.content(&mut original)?);
        let (mut document, matches) = self.change(source)?;
        entry.matches = matches;
        if !document.is_dirty() {
            entry.status = if matches == Some(0) {
                Status::Unmatched
            } else {
                Status::Unchanged
            };
            return Ok(None);
        }
        let output = self.output(path, &document)?;
        entry.output = Some(self.content(&mut document)?);
        entry.output_path = output
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned());
        let plan = PatchPlan::new(&document)?;
        entry.change_count = plan.ranges().len();
        let limit = if self.json {
            MAX_FILE_CHANGES.min(MAX_REPORT_CHANGES - self.listed)
        } else {
            TEXT_CHANGES
        };
        for range in plan.ranges().iter().take(limit) {
            entry.changes.push(Change {
                offset: range.original.offset.get(),
                removed: range.original.len,
                inserted: range.current.len,
                before: shown(&mut original, range.original)?,
                after: shown(&mut document, range.current)?,
            });
        }
        self.listed += entry.changes.len();
        entry.status = Status::Planned;
        Ok(Some(Planned { stamp, output }))
    }

    /// Apply the operation to an open file, in memory.
    fn change(&self, source: FileSource) -> Result<(Document<FileSource>, Option<usize>), Stop> {
        match &self.operation {
            Operation::Script { script, commands } => {
                let (editor, _) = run_script(
                    script,
                    commands.clone(),
                    source,
                    PlaybackStart::default(),
                    JumpPastEnd::Refuse,
                )?;
                Ok((editor.into_document(), None))
            }
            Operation::Replace(Replacement { bytes, matches }) => {
                let mut document = Document::new(source);
                let mut scan = HexReplacementScan::new(bytes.clone(), &document);
                let total = document.len();
                let mut done = 0;
                while !scan.step(&mut document, MAX_READ_BYTES)? {
                    done += MAX_READ_BYTES as u64;
                    self.advance(done, total)?;
                }
                let found = scan.matches().len();
                if let Some(required) = matches
                    && found != *required
                {
                    return Err(Stop::Failed(format!(
                        "{}, and --matches requires {required}",
                        counted(found, "match", "matches")
                    )));
                }
                scan.apply(&mut document)?;
                Ok((document, Some(found)))
            }
        }
    }

    /// Where the result goes, and whether it can go there.
    fn output(
        &mut self,
        path: &Path,
        document: &Document<FileSource>,
    ) -> Result<Option<PathBuf>, Stop> {
        let directory = match &self.destination {
            Destination::Plan => return Ok(None),
            Destination::InPlace => {
                let source = document.source();
                let mut restriction = source.replacement_restriction()?;
                // Only an edit that keeps the length can go into the file itself.
                if restriction.is_none()
                    && document.len() != source.len()
                    && source.link_count()? > 1
                {
                    restriction = Some(ReplacementRestriction::HardLinked);
                }
                return match restriction {
                    Some(restriction) => Err(Stop::Failed(refusal(restriction).into())),
                    None => Ok(None),
                };
            }
            Destination::Directory(directory) => directory,
        };
        let name = path
            .file_name()
            .ok_or_else(|| Stop::Failed("the path has no file name".into()))?;
        let output = directory.join(name);
        if !self.names.insert(name.into()) {
            return Err(Stop::Failed(format!(
                "another file is written to {}",
                escaped_text(&output.to_string_lossy())
            )));
        }
        match std::fs::symlink_metadata(&output) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Some(output)),
            Err(error) => Err(error.into()),
            Ok(_) => Err(Stop::Failed(format!(
                "{} already exists",
                escaped_text(&output.to_string_lossy())
            ))),
        }
    }

    /// Run the operation again on the file as it was planned, and write the result.
    fn write(&self, path: &Path, planned: &Planned) -> Result<(), Stop> {
        self.interrupt.check()?;
        let source = FileSource::open(path)?;
        if planned.stamp.check(&source).is_err() {
            return Err(Stop::Failed(
                "the file changed after it was planned. It was not written".into(),
            ));
        }
        let (mut document, _) = self.change(source)?;
        let mut job = match &planned.output {
            Some(output) => SaveJob::begin_copy(&document, output, false)?,
            None => match SaveJob::begin(&document, false)? {
                SaveStart::Staging(job) => job,
                SaveStart::Unchanged(_) => return Ok(()),
            },
        };
        while !job.is_staged() {
            let (done, total) = job.progress();
            self.advance(done, total)?;
            job.step(&mut document)?;
        }
        self.interrupt.check()?;
        match job.commit(&document)? {
            SaveCommit::Replacement(_) | SaveCommit::Copy(_) => Ok(()),
            SaveCommit::Device(_) => Err(Stop::Failed("expected a file".into())),
        }
    }

    /// The size, and the hash for the report that a program reads.
    fn content<S: ByteSource>(&self, document: &mut Document<S>) -> Result<Content, Stop> {
        let size = document.len();
        if !self.json {
            return Ok(Content { size, sha256: None });
        }
        let mut hash = Sha256::new();
        let mut buffer = vec![0; MAX_READ_BYTES];
        let mut offset = 0;
        while offset < size {
            self.advance(offset, size)?;
            let count = document.read_at(FileOffset::new(offset), &mut buffer)?;
            if count == 0 {
                return Err(Stop::Failed("the file ended early".into()));
            }
            hash.update(&buffer[..count]);
            offset += count as u64;
        }
        Ok(Content {
            size,
            sha256: Some(hex(&hash.finalize())),
        })
    }
}

fn refusal(restriction: ReplacementRestriction) -> &'static str {
    match restriction {
        ReplacementRestriction::SymbolicLink => {
            "a symbolic link is not replaced. Name the file it points to, or use --output-dir"
        }
        ReplacementRestriction::HardLinked => {
            "the file has several names, and saving it needs a new file. Use --output-dir"
        }
        ReplacementRestriction::ReadOnly => "the file is read-only. Use --output-dir",
        ReplacementRestriction::InUse => "the file is in use. End the program or use --output-dir",
        ReplacementRestriction::ArchiveMember => "a member of an archive cannot be replaced",
    }
}

fn shown<S: ByteSource>(document: &mut Document<S>, range: FileRange) -> Result<String, Stop> {
    let mut bytes = [0; SHOWN_BYTES];
    let length = usize::try_from(range.len).map_or(SHOWN_BYTES, |len| len.min(SHOWN_BYTES));
    let count = if length == 0 {
        0
    } else {
        document.read_at(range.offset, &mut bytes[..length])?
    };
    Ok(hex(&bytes[..count]))
}

fn counted(count: usize, one: &str, many: &str) -> String {
    match count {
        0 => format!("no {one}"),
        1 => format!("1 {one}"),
        _ => format!("{count} {many}"),
    }
}

/// One line about all files. It is the error of the program if one of them has no result.
fn summary(files: &[Entry], writes: bool) -> Result<String, String> {
    let count = |status| files.iter().filter(|file| file.status == status).count();
    let mut line = format!("{}: ", counted(files.len(), "file", "files"));
    let parts: Vec<_> = [
        (Status::Written, "written"),
        (Status::Planned, "to change"),
        (Status::Unmatched, "without a match"),
        (Status::Unchanged, "unchanged"),
        (Status::Failed, "failed"),
        (Status::Canceled, "canceled"),
        (Status::NotStarted, "not started"),
    ]
    .into_iter()
    .map(|(status, text)| (count(status), text))
    .filter(|(count, _)| *count != 0)
    .map(|(count, text)| format!("{count} {text}"))
    .collect();
    line.push_str(&parts.join(", "));
    if count(Status::Written) == 0 {
        line.push_str(". Nothing was written");
    }
    if files.iter().any(Entry::needs_attention) {
        return Err(line);
    }
    if !writes && count(Status::Planned) != 0 {
        line.push_str(". Use --output-dir DIR or --in-place to write");
    }
    Ok(line)
}

impl Entry {
    fn new(path: &Path) -> Self {
        Self {
            path: path.to_string_lossy().into_owned(),
            status: Status::Failed,
            error: None,
            matches: None,
            input: None,
            output: None,
            output_path: None,
            change_count: 0,
            changes: Vec::new(),
        }
    }

    fn stop(&mut self, stop: Stop) {
        (self.status, self.error) = match stop {
            Stop::Canceled => (Status::Canceled, None),
            Stop::Failed(error) => (Status::Failed, Some(error)),
            Stop::Written(error) => (Status::Written, Some(error)),
        };
    }

    /// Whether the exit code has to say that this file needs attention.
    fn needs_attention(&self) -> bool {
        self.error.is_some() || matches!(self.status, Status::Canceled | Status::NotStarted)
    }

    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        write!(output, "{}: ", escaped_text(&self.path))?;
        match self.status {
            Status::Unmatched => writeln!(output, "no match"),
            Status::Unchanged => writeln!(output, "nothing to change"),
            Status::Canceled => writeln!(output, "canceled"),
            Status::NotStarted => writeln!(output, "not started"),
            Status::Failed => writeln!(
                output,
                "failed: {}",
                self.error.as_deref().unwrap_or("unknown error")
            ),
            Status::Written => {
                write!(output, "{} written", self.counted_changes())?;
                if let Some(path) = &self.output_path {
                    write!(output, " to {}", escaped_text(path))?;
                }
                if let Some(error) = &self.error {
                    write!(output, ", but {error}")?;
                }
                writeln!(output)
            }
            Status::Planned => {
                write!(output, "{}", self.counted_changes())?;
                if let (Some(input), Some(result)) = (&self.input, &self.output)
                    && input.size != result.size
                {
                    write!(output, ", {} -> {} bytes", input.size, result.size)?;
                }
                writeln!(output)?;
                for change in &self.changes {
                    let before = change.side(&change.before, change.removed);
                    let after = change.side(&change.after, change.inserted);
                    writeln!(output, "  {:08X}  {before} -> {after}", change.offset)?;
                }
                match self.change_count - self.changes.len() {
                    0 => Ok(()),
                    more => writeln!(output, "  and {more} more"),
                }
            }
        }
    }

    fn counted_changes(&self) -> String {
        counted(self.change_count, "change", "changes")
    }
}

impl Change {
    fn side(&self, bytes: &str, length: u64) -> String {
        if length == 0 {
            return "nothing".into();
        }
        let mut text = String::new();
        for (index, digit) in bytes.chars().enumerate() {
            if index != 0 && index % 2 == 0 {
                text.push(' ');
            }
            text.push(digit.to_ascii_uppercase());
        }
        if length > SHOWN_BYTES as u64 {
            text.push_str(&format!(" ... ({length} bytes)"));
        }
        text
    }
}

/// One line on a terminal that says which file is in work. The report does not have it.
struct Progress {
    output: Option<Box<dyn Write>>,
    files: usize,
    label: String,
    /// The cells of the line on the screen.
    shown: usize,
    drawn: Instant,
}

impl Progress {
    /// Redraw at most this often.
    const PAUSE: Duration = Duration::from_millis(100);

    fn new(files: usize) -> Self {
        let output = io::stderr();
        Self::to(
            output
                .is_terminal()
                .then(|| Box::new(output) as Box<dyn Write>),
            files,
        )
    }

    fn to(output: Option<Box<dyn Write>>, files: usize) -> Self {
        Self {
            output,
            files,
            label: String::new(),
            shown: 0,
            drawn: Instant::now(),
        }
    }

    fn file(&mut self, work: &str, index: usize, path: &Path) {
        if self.output.is_some() {
            let name = escaped_text(&path.file_name().unwrap_or_default().to_string_lossy());
            let name: String = name.chars().take(40).collect();
            self.label = format!("{work} {} of {}: {name}", index + 1, self.files);
        }
    }

    fn part(&mut self, done: u64, total: u64) {
        if self.output.is_some() && self.drawn.elapsed() >= Self::PAUSE {
            let percent = u128::from(done.min(total)) * 100 / u128::from(total.max(1));
            self.draw(&format!("{} {percent}%", self.label));
        }
    }

    /// Remove the line before the report writes its own.
    fn clear(&mut self) {
        if self.shown > 0 {
            self.draw("");
        }
    }

    fn draw(&mut self, line: &str) {
        let width = Span::raw(line).width();
        if let Some(output) = &mut self.output {
            let blank = self.shown.saturating_sub(width);
            // A report is worth more than its progress, so an error ends the line.
            if write!(output, "\r{line}{:blank$}\r", "")
                .and_then(|()| output.flush())
                .is_err()
            {
                self.output = None;
            }
        }
        self.shown = width;
        self.drawn = Instant::now();
    }
}

/// Ctrl+C ends the run at the next safe place, so that the report is complete.
struct Interrupt {
    #[cfg(unix)]
    requested: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg(windows)]
    control: hiewbie_windows_input::ConsoleControl,
}

impl Interrupt {
    fn register() -> io::Result<Self> {
        #[cfg(unix)]
        {
            use signal_hook::{consts::signal::SIGINT, flag};
            let requested = std::sync::Arc::default();
            // A second Ctrl+C ends the program at once.
            flag::register_conditional_shutdown(SIGINT, 130, std::sync::Arc::clone(&requested))?;
            flag::register(SIGINT, std::sync::Arc::clone(&requested))?;
            Ok(Self { requested })
        }
        #[cfg(windows)]
        Ok(Self {
            control: hiewbie_windows_input::ConsoleControl::register()?,
        })
    }

    fn requested(&self) -> bool {
        #[cfg(unix)]
        return self.requested.load(std::sync::atomic::Ordering::SeqCst);
        #[cfg(windows)]
        return self.control.check().is_err();
    }

    fn check(&self) -> Result<(), Stop> {
        if self.requested() {
            Err(Stop::Canceled)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// One test, because the console of Windows has one handler for Ctrl+C.
    #[test]
    fn what_changes_after_the_plan_is_not_overwritten() {
        let directory = tempfile::tempdir().unwrap();
        let path = |name: &str| directory.path().join(name);
        for name in ["changed", "taken", "good"] {
            fs::write(path(name), [1, 2, 3]).unwrap();
        }
        fs::create_dir(path("out")).unwrap();
        let mut run = Run {
            operation: Operation::Replace(Replacement {
                bytes: HexReplacement::parse("02", "09").unwrap(),
                matches: None,
            }),
            destination: Destination::Directory(path("out")),
            json: false,
            interrupt: Interrupt::register().unwrap(),
            stamps: Vec::new(),
            names: HashSet::new(),
            listed: 0,
            progress: RefCell::new(Progress::to(None, 3)),
        };
        let mut plan = |name| run.plan(&path(name)).1.unwrap();
        let (changed, taken, good) = (plan("changed"), plan("taken"), plan("good"));

        fs::write(path("changed"), [1, 2, 3, 4]).unwrap();
        fs::write(path("out/taken"), [7]).unwrap();
        let failure = |result| match result {
            Err(Stop::Failed(error)) => error,
            _ => panic!("the write did not fail"),
        };
        let error = failure(run.write(&path("changed"), &changed));
        assert!(error.starts_with("the file changed after"), "{error}");
        let error = failure(run.write(&path("taken"), &taken));
        assert!(error.contains("already exists"), "{error}");
        assert!(run.write(&path("good"), &good).is_ok());

        assert!(!path("out/changed").exists());
        assert_eq!(fs::read(path("out/taken")).unwrap(), [7]);
        assert_eq!(fs::read(path("out/good")).unwrap(), [1, 9, 3]);
        assert_eq!(fs::read_dir(path("out")).unwrap().count(), 2);
    }

    #[test]
    fn a_progress_line_names_the_file_and_leaves_nothing_behind() {
        #[derive(Clone, Default)]
        struct Shared(std::rc::Rc<RefCell<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.borrow_mut().write(bytes)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let shared = Shared::default();
        let mut progress = Progress::to(Some(Box::new(shared.clone())), 12);
        progress.file("Planning", 2, Path::new("folder/a\u{1b}[2J.dll"));
        // A file that takes no time draws nothing.
        progress.part(1, 4);
        progress.clear();
        assert!(shared.0.borrow().is_empty());

        progress.drawn -= Progress::PAUSE;
        progress.part(1, 4);
        let line = String::from_utf8(shared.0.take()).unwrap();
        assert!(
            line.starts_with("\rPlanning 3 of 12: a") && line.ends_with(" 25%\r"),
            "{line:?}"
        );
        assert!(!line.contains('\u{1b}'), "{line:?}");
        progress.clear();
        let blank = String::from_utf8(shared.0.take()).unwrap();
        assert_eq!(
            blank.trim_matches('\r').len(),
            line.trim_matches('\r').len()
        );
        assert!(blank.trim_matches('\r').chars().all(|cell| cell == ' '));

        // A position past the end and an empty file are no error.
        progress.drawn -= Progress::PAUSE;
        progress.part(9, 4);
        assert!(shared.0.take().ends_with(b" 100%\r"));
        progress.drawn -= Progress::PAUSE;
        progress.part(0, 0);
        let line = String::from_utf8(shared.0.take()).unwrap();
        assert!(line.contains(": a") && line.contains(" 0%"), "{line:?}");
    }
}
