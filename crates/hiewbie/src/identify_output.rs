//! `--identify`: one line for every file, without a terminal.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hiewbie::file::FileSource;
use hiewbie_core::magic::{self, FileType};
use hiewbie_core::{ByteSource as _, Document};
use serde::Serialize;

use crate::terminal::escaped_text;

const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Request {
    json: bool,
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
    },
    Failed {
        error: String,
    },
}

impl Request {
    /// Reads the arguments after `--identify`.
    pub(super) fn parse(args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let mut request = Self {
            json: false,
            paths: Vec::new(),
        };
        let mut options = true;
        for argument in args {
            if options && argument == "--" {
                options = false;
            } else if options && argument == "--json" {
                request.json = true;
            } else if options && argument.to_string_lossy().starts_with('-') {
                return Err(format!(
                    "--identify accepts only --json and files, not {}",
                    argument.to_string_lossy()
                ));
            } else if argument.is_empty() {
                return Err("--identify requires file names that are not empty".into());
            } else {
                request.paths.push(argument.into());
            }
        }
        if request.paths.is_empty() {
            return Err("--identify requires at least one file".into());
        }
        Ok(request)
    }

    /// Describes every file. A file that cannot be read does not stop the
    /// others; the error names how many there were.
    pub(super) fn run(self, output: &mut impl Write) -> Result<(), String> {
        let mut failed = 0;
        let mut files = Vec::new();
        for path in &self.paths {
            let result = describe(path);
            failed += usize::from(matches!(result, Outcome::Failed { .. }));
            let path = path.to_string_lossy();
            if self.json {
                files.push(Entry {
                    path: path.into_owned(),
                    result,
                });
                continue;
            }
            match ended(write_line(output, &path, &result))? {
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

fn write_line(output: &mut impl Write, path: &str, result: &Outcome) -> io::Result<()> {
    let path = escaped_text(path);
    match result {
        Outcome::Known {
            description,
            partial,
            ..
        } => {
            write!(output, "{path}: {description}")?;
            if let Some(reason) = partial {
                write!(output, " (partial: {})", escaped_text(reason))?;
            }
            writeln!(output)
        }
        Outcome::Failed { error } => {
            writeln!(output, "{path}: cannot open ({})", escaped_text(error))
        }
    }
}

fn describe(path: &Path) -> Outcome {
    if path.is_dir() {
        return Outcome::Known {
            size: None,
            description: "directory".into(),
            partial: None,
        };
    }
    let source = match FileSource::open(path) {
        Ok(source) => source,
        Err(error) => {
            return Outcome::Failed {
                error: error.to_string(),
            };
        }
    };
    let size = source.len();
    let FileType { description, limit } = magic::identify(&mut Document::new(source));
    Outcome::Known {
        size: Some(size),
        description,
        partial: limit.map(|limit| limit.to_string()),
    }
}
