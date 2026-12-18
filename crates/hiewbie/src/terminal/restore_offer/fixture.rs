//! The layout that a fallback save stopped before its link leaves, for the
//! Files and History tests. A real stop is exercised by the library's
//! process tests and the PTY fault replay. Here the record comes from a save
//! refused after staging, and the reservation is arranged the way the
//! fallback arranges it.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use hiewbie::file::{FileSource, SaveJob, SaveStart};
use hiewbie_core::{Document, FileOffset};

pub(in crate::terminal) const ORIGINAL: &[u8] = b"ABCD";
pub(in crate::terminal) const RESERVATION: &str = ".hiewbie-reserve-Ab12Cd";

/// Write `source.bin` and leave the complete record of a save of it that
/// was refused after staging. The path still holds the original.
pub(in crate::terminal) fn refused_save(directory: &Path) -> PathBuf {
    let source = directory.join("source.bin");
    fs::write(&source, ORIGINAL).unwrap();
    let written = fs::metadata(&source).unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document.insert_fill(FileOffset::new(1), 3, b'!').unwrap();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected a staged save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    // Advance only the change time, which refuses publication after the
    // record is written and keeps every other recorded field. A coarse clock
    // can stamp the link in the same tick as the write, so repeat it until
    // the change time moves.
    let link = directory.join("link");
    let moved = (0..8).any(|_| {
        std::thread::sleep(Duration::from_millis(25));
        fs::hard_link(&source, &link).unwrap();
        fs::remove_file(&link).unwrap();
        let after = fs::metadata(&source).unwrap();
        (after.ctime(), after.ctime_nsec()) != (written.ctime(), written.ctime_nsec())
    });
    assert!(
        moved,
        "the fixture filesystem did not advance the change time"
    );
    assert!(job.commit(&document).is_err());
    source
}

/// Move the original into a reservation and pin the stage beside it, as the
/// fallback does before it links the stage into the empty path.
pub(in crate::terminal) fn reserve(directory: &Path) -> PathBuf {
    let reservation = directory.join(RESERVATION);
    fs::create_dir(&reservation).unwrap();
    fs::rename(directory.join("source.bin"), reservation.join("original")).unwrap();
    fs::hard_link(stage(directory), reservation.join("ready")).unwrap();
    reservation
}

fn stage(directory: &Path) -> PathBuf {
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains(".hiewbie-save-"))
        .unwrap()
}

/// Every name in `directory` and in its reservations, sorted. The record
/// and the stage keep only their prefix.
pub(in crate::terminal) fn entries(directory: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().unwrap().is_dir() {
            for inner in fs::read_dir(entry.path()).unwrap() {
                let inner = inner.unwrap().file_name();
                names.push(format!("{name}/{}", inner.to_string_lossy()));
            }
        }
        names.push(
            [".hiewbie-recovery-", ".hiewbie-save-"]
                .into_iter()
                .find(|prefix| name.starts_with(prefix))
                .map_or(name.clone(), |prefix| format!("{prefix}*")),
        );
    }
    names.sort();
    names
}

fn sorted(names: &[&str], others: &[&str]) -> Vec<String> {
    let mut names = names
        .iter()
        .chain(others)
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

/// What `refused_save` and `reserve` leave beside `others`.
pub(in crate::terminal) fn reserved_entries(others: &[&str]) -> Vec<String> {
    sorted(
        &[
            ".hiewbie-recovery-*",
            RESERVATION,
            ".hiewbie-reserve-Ab12Cd/original",
            ".hiewbie-reserve-Ab12Cd/ready",
            ".hiewbie-save-*",
        ],
        others,
    )
}

/// After Y the original is back. The record and the stage stay for
/// `--recover-copy` or Clear.
pub(in crate::terminal) fn restored_entries(others: &[&str]) -> Vec<String> {
    sorted(
        &[".hiewbie-recovery-*", ".hiewbie-save-*", "source.bin"],
        others,
    )
}
