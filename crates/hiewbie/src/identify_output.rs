//! `--identify`: what every file is, and the facts about an executable,
//! without a terminal.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hiewbie::file::masks::FileArgument;
use hiewbie_core::magic::{self, FileType};
use hiewbie_core::summary::{self, Summary, Value};
use hiewbie_core::{ByteSource as _, Document};
use serde::ser::{SerializeMap as _, SerializeStruct as _};
use serde::{Serialize, Serializer};

use crate::terminal::escaped_text;

const SCHEMA_VERSION: u32 = 1;
const NOTE: &str = "Note";

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Request {
    json: bool,
    /// Leave out the facts about executables.
    brief: bool,
    paths: Vec<PathBuf>,
}

#[derive(Serialize)]
struct Report {
    schema_version: u32,
    files: Vec<Entry>,
}

#[derive(Serialize)]
struct Entry {
    path: String,
    #[serde(flatten)]
    result: Outcome,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Outcome {
    Known {
        /// Absent for a directory.
        #[serde(skip_serializing_if = "Option::is_none")]
        size: Option<u64>,
        #[serde(rename = "type")]
        description: String,
        /// Why the description is not complete.
        #[serde(skip_serializing_if = "Option::is_none")]
        partial: Option<String>,
        /// Absent for a file that is no executable.
        #[serde(flatten)]
        executable: Option<Facts>,
    },
    Failed {
        error: String,
    },
}

#[derive(Serialize)]
struct Facts {
    #[serde(rename = "executable", serialize_with = "facts_by_key")]
    summary: Summary,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
}

/// An object with the facts in their order.
fn facts_by_key<S: Serializer>(summary: &Summary, serializer: S) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(summary.facts.len()))?;
    for fact in &summary.facts {
        map.serialize_entry(fact.key, &JsonValue(&fact.value))?;
    }
    map.end()
}

struct JsonValue<'a>(&'a Value);

impl Serialize for JsonValue<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Text(text) => serializer.serialize_str(text),
            Value::Number(number) => serializer.serialize_u64(*number),
            Value::Range(range) => {
                let mut object = serializer.serialize_struct("Range", 2)?;
                object.serialize_field("offset", &range.offset.get())?;
                object.serialize_field("size", &range.len)?;
                object.end()
            }
            Value::List(names) => names.serialize(serializer),
        }
    }
}

impl Request {
    /// Reads the arguments after `--identify`.
    pub(super) fn parse(args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let mut request = Self {
            json: false,
            brief: false,
            paths: Vec::new(),
        };
        let (mut options, mut subfolders) = (true, false);
        let mut files = Vec::new();
        for argument in args {
            if options && argument == "--" {
                options = false;
            } else if options && argument == "--json" {
                request.json = true;
            } else if options && argument == "--brief" {
                request.brief = true;
            } else if options && FileArgument::is_subfolder_switch(&argument.to_string_lossy()) {
                subfolders = true;
            } else if options && argument.to_string_lossy().starts_with('-') {
                return Err(format!(
                    "--identify accepts only --json, --brief, --subfolders and files, not {}",
                    argument.to_string_lossy()
                ));
            } else if argument.is_empty() {
                return Err("--identify requires file names that are not empty".into());
            } else {
                let path = argument.into();
                files.push(if options {
                    FileArgument::Name { path, subfolders }
                } else {
                    FileArgument::Exact(path)
                });
            }
        }
        if files.is_empty() {
            return Err("--identify requires at least one file".into());
        }
        request.paths = crate::expand_masks(files)?;
        Ok(request)
    }

    /// Describes every file. A file that cannot be read does not stop the
    /// others; the error names how many there were.
    pub(super) fn run(self, output: &mut impl Write) -> Result<(), String> {
        let mut failed = 0;
        let mut files = Vec::new();
        for path in &self.paths {
            let result = describe(path, self.brief);
            failed += usize::from(matches!(result, Outcome::Failed { .. }));
            let path = path.to_string_lossy();
            if self.json {
                files.push(Entry {
                    path: path.into_owned(),
                    result,
                });
                continue;
            }
            match ended(write_text(output, &path, &result))? {
                Ended::No => {}
                Ended::Yes => return Ok(()),
            }
        }
        if self.json {
            let report = Report {
                schema_version: SCHEMA_VERSION,
                files,
            };
            let written = serde_json::to_writer_pretty(&mut *output, &report)
                .map_err(io::Error::from)
                .and_then(|()| writeln!(output));
            if ended(written)? == Ended::Yes {
                return Ok(());
            }
        }
        match failed {
            0 => Ok(()),
            1 => Err("1 file could not be identified".into()),
            count => Err(format!("{count} files could not be identified")),
        }
    }
}

#[derive(Eq, PartialEq)]
enum Ended {
    No,
    /// The reader of a pipe has what it wants.
    Yes,
}

fn ended(written: io::Result<()>) -> Result<Ended, String> {
    match written {
        Ok(()) => Ok(Ended::No),
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(Ended::Yes),
        Err(error) => Err(format!("cannot print the file types: {error}")),
    }
}

fn write_text(output: &mut impl Write, path: &str, result: &Outcome) -> io::Result<()> {
    let path = escaped_text(path);
    match result {
        Outcome::Known {
            description,
            partial,
            executable,
            ..
        } => {
            write!(output, "{path}: {description}")?;
            if let Some(reason) = partial {
                write!(output, " (partial: {})", escaped_text(reason))?;
            }
            writeln!(output)?;
            executable
                .as_ref()
                .map_or(Ok(()), |facts| write_facts(output, facts))
        }
        Outcome::Failed { error } => {
            writeln!(output, "{path}: cannot open ({})", escaped_text(error))
        }
    }
}

fn write_facts(output: &mut impl Write, facts: &Facts) -> io::Result<()> {
    let facts_width = facts.summary.facts.iter().map(|fact| fact.label.len());
    let width = facts_width.chain([NOTE.len()]).max().unwrap_or(0);
    for fact in &facts.summary.facts {
        let value = fact.value.to_string();
        writeln!(output, "  {:width$}  {}", fact.label, escaped_text(&value))?;
    }
    for note in &facts.notes {
        writeln!(output, "  {NOTE:width$}  {}", escaped_text(note))?;
    }
    Ok(())
}

fn describe(path: &Path, brief: bool) -> Outcome {
    if path.is_dir() {
        return Outcome::Known {
            size: None,
            description: "directory".into(),
            partial: None,
            executable: None,
        };
    }
    let source = match hiewbie::archive::open_source(path) {
        Ok(source) => source,
        Err(error) => {
            return Outcome::Failed {
                error: error.to_string(),
            };
        }
    };
    let size = source.len();
    let mut document = Document::new(source);
    let FileType { description, limit } = magic::identify(&mut document);
    let summary = if brief {
        None
    } else {
        summary::summarize(&mut document)
    };
    Outcome::Known {
        size: Some(size),
        description,
        partial: limit.map(|limit| limit.to_string()),
        executable: summary.map(|mut summary| Facts {
            notes: std::mem::take(&mut summary.notes),
            summary,
        }),
    }
}
