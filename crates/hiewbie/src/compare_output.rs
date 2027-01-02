//! `--compare`: the differences of two files, with the offsets of both. The
//! comparison in the editor writes the same report.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hiewbie::file::{FileSource, SaveError};
use hiewbie_core::compare::{
    AlignProgress, Alignment, Anchor, AnchorSearch, Difference, DifferenceProgress, DifferenceScan,
    PartKind,
};
use hiewbie_core::patch::hex;
use hiewbie_core::{ByteSource, Document, FileOffset, MAX_READ_BYTES, parse_goto};
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use crate::terminal::escaped_text;

const SCHEMA_VERSION: u32 = 1;
const MAX_DIFFERENCES: usize = 65_536;
/// Bytes of one side in a report, so that a program can use them.
const MAX_REPORT_BYTES: u64 = 16 * 1024 * 1024;
/// Bytes of one side in a line of text.
const SHOWN_BYTES: u64 = 8;

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Request {
    left: PathBuf,
    right: PathBuf,
    anchors: Vec<(u64, u64)>,
    /// Look for inserted and removed bytes too.
    align: bool,
    json: bool,
}

#[derive(Serialize)]
struct File {
    path: String,
    length: u64,
    sha256: String,
}

#[derive(Serialize)]
struct Item {
    kind: &'static str,
    left_offset: u64,
    right_offset: u64,
    length: u64,
    /// Lowercase hex digits. A side without bytes here has an empty text.
    left: String,
    right: String,
}

/// Everything that differs, in the order of both files.
#[derive(Serialize)]
pub(super) struct Report {
    schema_version: u32,
    left: File,
    right: File,
    anchors: Vec<[u64; 2]>,
    /// False when there are more differences than a report holds.
    complete: bool,
    differences: Vec<Item>,
}

const fn kind_name(kind: PartKind) -> &'static str {
    match kind {
        PartKind::Paired => "changed",
        PartKind::LeftOnly => "left-only",
        PartKind::RightOnly => "right-only",
    }
}

/// The bytes of a difference in the left and the right file.
const fn lengths(difference: &Difference) -> (u64, u64) {
    match difference.kind {
        PartKind::Paired => (difference.length, difference.length),
        PartKind::LeftOnly => (difference.length, 0),
        PartKind::RightOnly => (0, difference.length),
    }
}

fn read<S: ByteSource>(
    document: &mut Document<S>,
    offset: u64,
    length: u64,
) -> Result<Vec<u8>, SaveError> {
    let mut bytes = vec![0; length as usize];
    let mut done = 0;
    for part in bytes.chunks_mut(MAX_READ_BYTES) {
        let count = document.read_at(FileOffset::new(offset + done), part)?;
        if count != part.len() {
            return Err(SaveError::Unsupported("a file is shorter than before"));
        }
        done += count as u64;
    }
    Ok(bytes)
}

fn file<S: ByteSource>(
    path: &Path,
    document: &mut Document<S>,
    canceled: &dyn Fn() -> bool,
) -> Result<File, SaveError> {
    let mut hash = Sha256::new();
    let length = document.len();
    let mut at = 0;
    while at < length {
        if canceled() {
            return Err(SaveError::Canceled);
        }
        let part = read(document, at, (length - at).min(MAX_READ_BYTES as u64))?;
        hash.update(&part);
        at += part.len() as u64;
    }
    Ok(File {
        path: path.to_string_lossy().into_owned(),
        length,
        sha256: hex(&hash.finalize()),
    })
}

impl Report {
    pub(super) fn new<L: ByteSource, R: ByteSource>(
        (left_path, left): (&Path, &mut Document<L>),
        (right_path, right): (&Path, &mut Document<R>),
        alignment: &Alignment,
        canceled: &dyn Fn() -> bool,
    ) -> Result<Self, SaveError> {
        let mut report = Self {
            schema_version: SCHEMA_VERSION,
            left: file(left_path, left, canceled)?,
            right: file(right_path, right, canceled)?,
            anchors: alignment
                .anchors()
                .iter()
                .map(|anchor| [anchor.left, anchor.right])
                .collect(),
            complete: true,
            differences: Vec::new(),
        };
        let mut scan = DifferenceScan::all(alignment);
        let mut total = (0, 0);
        loop {
            if canceled() {
                return Err(SaveError::Canceled);
            }
            let difference = match scan.step(left, right, MAX_READ_BYTES)? {
                DifferenceProgress::Found(difference) => difference,
                DifferenceProgress::Pending(_) => continue,
                DifferenceProgress::Finished => break,
            };
            let (in_left, in_right) = lengths(&difference);
            total = (total.0 + in_left, total.1 + in_right);
            if report.differences.len() == MAX_DIFFERENCES
                || total.0.max(total.1) > MAX_REPORT_BYTES
            {
                report.complete = false;
                break;
            }
            report.differences.push(Item {
                kind: kind_name(difference.kind),
                left_offset: difference.left,
                right_offset: difference.right,
                length: difference.length,
                left: hex(&read(left, difference.left, in_left)?),
                right: hex(&read(right, difference.right, in_right)?),
            });
        }
        Ok(report)
    }

    pub(super) fn json(&self) -> Result<Vec<u8>, SaveError> {
        let mut text = serde_json::to_vec_pretty(self).map_err(io::Error::from)?;
        text.push(b'\n');
        Ok(text)
    }

    fn write_text(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(
            output,
            "{} -> {}",
            escaped_text(&self.left.path),
            escaped_text(&self.right.path)
        )?;
        for item in &self.differences {
            let shown = |digits: &str| {
                let mut text = String::new();
                for pair in digits.as_bytes().chunks(2).take(SHOWN_BYTES as usize) {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&String::from_utf8_lossy(pair).to_uppercase());
                }
                if item.length > SHOWN_BYTES {
                    text.push_str(" ...");
                }
                text
            };
            let (left, right) = (shown(&item.left), shown(&item.right));
            let bytes = match item.kind {
                "changed" => format!("{left} -> {right}"),
                _ => format!("{left}{right}"),
            };
            writeln!(
                output,
                "  {:08X}  {:08X}  {:<10} {:>6}  {bytes}",
                item.left_offset, item.right_offset, item.kind, item.length
            )?;
        }
        let sum = |kind: &str| -> u64 {
            self.differences
                .iter()
                .filter(|item| item.kind == kind)
                .map(|item| item.length)
                .sum()
        };
        if self.differences.is_empty() {
            return writeln!(output, "No differences in {} bytes", self.left.length);
        }
        writeln!(
            output,
            "{}{} differences{}: {} bytes changed, {} only left, {} only right",
            if self.complete { "" } else { "The first " },
            self.differences.len(),
            if self.anchors.is_empty() {
                " at equal offsets"
            } else {
                ""
            },
            sum("changed"),
            sum("left-only"),
            sum("right-only")
        )
    }
}

impl Request {
    /// Reads the arguments after `--compare`.
    pub(super) fn parse(args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let mut args = args;
        let mut paths = Vec::new();
        let (mut anchors, mut json, mut align, mut options) = (Vec::new(), false, false, true);
        while let Some(argument) = args.next() {
            let text = argument.to_string_lossy();
            if !options || !text.starts_with('-') {
                paths.push(PathBuf::from(argument));
                continue;
            }
            match &*text {
                "--" => options = false,
                "--json" => json = true,
                "--align" => align = true,
                "--anchor" => {
                    let value = args.next().ok_or("--anchor requires LEFT:RIGHT")?;
                    anchors.push(anchor(&value.to_string_lossy())?);
                }
                _ => return Err(format!("--compare does not accept {}", escaped_text(&text))),
            }
        }
        let [left, right] = <[PathBuf; 2]>::try_from(paths)
            .map_err(|_| "--compare requires exactly two files".to_owned())?;
        Ok(Self {
            left,
            right,
            anchors,
            align,
            json,
        })
    }

    pub(super) fn run(self, output: &mut impl Write) -> Result<(), String> {
        let open = |path: &Path| {
            FileSource::open(path)
                .map(Document::new)
                .map_err(|error| format!("cannot open {}: {error}", path.display()))
        };
        let (mut left, mut right) = (open(&self.left)?, open(&self.right)?);
        let mut alignment = Alignment::new(left.len(), right.len());
        for (left, right) in self.anchors {
            let before = alignment.anchors().len();
            alignment
                .set(Anchor { left, right })
                .map_err(|error| format!("--anchor {left:X}:{right:X}: {error}"))?;
            if alignment.anchors().len() <= before {
                return Err(format!(
                    "--anchor {left:X}:{right:X} crosses another anchor"
                ));
            }
        }
        if self.align {
            let mut search = AnchorSearch::new(&alignment);
            while let AlignProgress::Pending { .. } = search
                .step(&mut left, &mut right, MAX_READ_BYTES)
                .map_err(|error| format!("--align: {error}"))?
            {}
            alignment = search.into_alignment();
        }
        let report = Report::new(
            (&self.left, &mut left),
            (&self.right, &mut right),
            &alignment,
            &|| false,
        )
        .map_err(|error| error.to_string())?;
        for document in [&left, &right] {
            document
                .source()
                .check_unchanged()
                .map_err(|error| error.to_string())?;
        }
        let written = if self.json {
            let text = report.json().map_err(|error| error.to_string())?;
            output.write_all(&text)
        } else {
            report.write_text(output)
        };
        written
            .and_then(|()| output.flush())
            .map_err(|error| format!("cannot print the report: {error}"))
    }
}

fn anchor(text: &str) -> Result<(u64, u64), String> {
    let invalid = || {
        format!(
            "--anchor requires two file offsets as LEFT:RIGHT, not {}",
            escaped_text(text)
        )
    };
    let (left, right) = text.split_once(':').ok_or_else(invalid)?;
    // An offset and not an expression, because nothing is open yet.
    let offset = |text: &str| {
        (!text.starts_with(['+', '-']))
            .then(|| parse_goto(text, FileOffset::new(0), u64::MAX).ok())
            .flatten()
            .map(FileOffset::get)
            .ok_or_else(invalid)
    };
    Ok((offset(left)?, offset(right)?))
}
