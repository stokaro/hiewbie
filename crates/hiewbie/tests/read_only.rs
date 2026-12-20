//! Every function that writes a file refuses the open document, whatever name
//! leads to it. A read-only session relies on this for its exports.

use std::fs;
use std::path::{Path, PathBuf};

use hiewbie::file::{
    BlockExport, ExportFormat, ExportOffset, FileSource, PatchExport, SaveJob, ScreenDestination,
    append_to_file, name_transfer::write_names, write_new_file, write_new_transform_file,
};
use hiewbie_core::formats::FileRange;
use hiewbie_core::patch::PatchPlan;
use hiewbie_core::{Document, FileOffset};

const ORIGINAL: &[u8] = b"the opened source";

/// The path of the source, a hard link and, where the test may create one, a
/// symbolic link. A filesystem that ignores case adds one more name.
fn names_of(source: &Path) -> Vec<PathBuf> {
    let mut names = vec![source.to_owned()];
    let hard = source.with_file_name("hard.names");
    fs::hard_link(source, &hard).unwrap();
    names.push(hard);
    #[cfg(unix)]
    {
        let symbolic = source.with_file_name("symbolic.names");
        std::os::unix::fs::symlink(source, &symbolic).unwrap();
        names.push(symbolic);
    }
    let upper = source.with_file_name("SOURCE.NAMES");
    if upper.exists() {
        names.push(upper);
    }
    names
}

#[test]
fn no_export_reaches_the_open_document_through_any_of_its_names() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.names");
    fs::write(&path, ORIGINAL).unwrap();
    let names = names_of(&path);
    let document = Document::new(FileSource::open(&path).unwrap());
    let source = document.source();
    let range = FileRange {
        offset: FileOffset::new(0),
        len: 4,
    };
    let start = ExportOffset::Absolute(FileOffset::new(0));
    for name in &names {
        // `true` is the answer of a user who agreed to replace the file.
        let refused = [
            ("block", {
                BlockExport::begin(&document, range, name, start, true).is_err()
            }),
            ("append", {
                BlockExport::begin(&document, range, name, ExportOffset::Append, true).is_err()
            }),
            ("printed block", {
                let format = ExportFormat::PrintHex;
                BlockExport::begin_with_format(&document, range, name, start, true, format).is_err()
            }),
            (
                "range copy",
                BlockExport::begin_range_copy(&document, range, name, true).is_err(),
            ),
            ("patch", {
                let plan = PatchPlan::new(&document).unwrap();
                PatchExport::begin(&document, plan, name, true).is_err()
            }),
            (
                "screen, strings and print",
                ScreenDestination::prepare(source, name).is_err(),
            ),
            (
                "copy of the document",
                SaveJob::begin_copy(&document, name, true).is_err(),
            ),
            (
                "Crypt result",
                write_new_transform_file(source, name, b"new").is_err(),
            ),
            (
                "derived output",
                write_new_file(source, name, b"new").is_err(),
            ),
            (
                "appended output",
                append_to_file(source, name, b"new").is_err(),
            ),
            ("Names", write_names(source, name, b"new", true).is_err()),
        ];
        for (export, refused) in refused {
            assert!(refused, "{export} to {}", name.display());
            assert_eq!(fs::read(&path).unwrap(), ORIGINAL, "{export}");
        }
    }
    // Nothing is left in the directory.
    let entries = fs::read_dir(directory.path()).unwrap().count();
    assert_eq!(entries, if cfg!(unix) { 3 } else { 2 });
}
