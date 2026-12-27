//! `--apply-patch PATCH FILE [OUTPUT]`.

use std::io::Write;
use std::path::PathBuf;

use hiewbie::file::{FileSource, PatchImport, SaveError, SaveJob, save_document};
use hiewbie_core::patch::PatchMatch;
use hiewbie_core::{Document, Editor};

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Request {
    patch: PathBuf,
    source: PathBuf,
    /// A new file for the result. Without it the source is saved.
    output: Option<PathBuf>,
}

impl Request {
    pub(crate) fn parse(
        args: impl IntoIterator<Item = std::ffi::OsString>,
    ) -> Result<Self, String> {
        let mut paths = args.into_iter().map(PathBuf::from);
        match (paths.next(), paths.next(), paths.next(), paths.next()) {
            (Some(patch), Some(source), output, None) => Ok(Self {
                patch,
                source,
                output,
            }),
            _ => Err("--apply-patch requires PATCH and FILE, and at most one OUTPUT".into()),
        }
    }
}

pub(crate) fn run(request: &Request) -> Result<(), String> {
    let ranges = apply(request).map_err(|error| error.to_string())?;
    let written = request.output.as_ref().unwrap_or(&request.source);
    let written = crate::terminal::escaped_text(&written.to_string_lossy());
    let changes = if ranges == 1 { "change" } else { "changes" };
    writeln!(std::io::stdout(), "{ranges} {changes} written to {written}")
        .map_err(|error| error.to_string())
}

fn apply(request: &Request) -> Result<usize, SaveError> {
    let mut document = Document::new(FileSource::open(&request.source)?);
    let mut check = PatchImport::open(&request.patch, &document)?;
    while !check.is_checked() {
        check.step(&mut document)?;
    }
    let (patch, matched) = check.finish()?;
    if matched != PatchMatch::Exact {
        return Err(SaveError::Unsupported(
            "the bytes that the patch replaces are the same, but others differ. Nothing was \
             written. In the editor, Ctrl+U and F4 apply the patch to such a file",
        ));
    }
    let mut editor = Editor::new(document, false);
    editor.apply_patch(&patch)?;
    let document = editor.document_mut();
    match &request.output {
        None => {
            save_document(document)?;
        }
        Some(output) => {
            let mut job = SaveJob::begin_copy(document, output, false)?;
            while !job.is_staged() {
                job.step(document)?;
            }
            job.commit(document)?;
        }
    }
    Ok(patch.ranges())
}
