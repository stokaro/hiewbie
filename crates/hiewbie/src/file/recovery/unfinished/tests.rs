//! What a review reads from the files of each kind of unfinished save.

use super::*;
use crate::file::save_faults::{Fault, with_fault};
use crate::file::{SaveJob, SaveStart, recovery_pending, save_document};
use hiewbie_core::Document;
use tempfile::TempDir;

const SOURCE: &[u8] = b"Original";

fn fixture(bytes: &[u8]) -> (TempDir, PathBuf, Document<FileSource>) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.bin");
    fs::write(&path, bytes).unwrap();
    let document = Document::new(FileSource::open(&path).unwrap());
    (directory, path, document)
}

/// Stop a save before the exchange. The complete copy and its record stay.
fn stopped(document: &mut Document<FileSource>) {
    with_fault(Fault::Replace, || {
        assert!(save_document(document).is_err());
    });
}

/// Give the hidden files beside `path` a second name each.
fn unfinished_files_of_a_running_save(path: &Path) -> Vec<PathBuf> {
    let files: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|name| name != path)
        .collect();
    for (index, name) in files.iter().enumerate() {
        fs::hard_link(name, path.with_file_name(format!("kept-{index}"))).unwrap();
    }
    files
}

fn edit(offset: u64, removed: u64, bytes: &[u8]) -> LiteralReplacement {
    LiteralReplacement {
        offset: FileOffset::new(offset),
        removed,
        bytes: bytes.to_vec(),
    }
}

#[test]
fn a_complete_copy_gives_its_changes_and_is_erased_with_its_record() {
    let (directory, path, mut document) = fixture(SOURCE);
    document.overwrite(FileOffset::new(0), b"o").unwrap();
    document.insert_fill(FileOffset::new(4), 2, b'!').unwrap();
    stopped(&mut document);
    assert_eq!(unfinished_files(&path).unwrap().len(), 2);
    let recovery = Recovery::open(&path).unwrap();
    let review = recovery.review().unwrap();
    assert_eq!(review.state, UnfinishedState::Ready);
    assert_eq!(review.edits.unwrap(), [edit(0, 1, b"o"), edit(4, 0, b"!!")]);
    recovery.verify_edit().unwrap();
    recovery.erase().unwrap();
    assert!(!recovery_pending(&path).unwrap());
    assert!(unfinished_files(&path).unwrap().is_empty());
    assert_eq!(fs::read(&path).unwrap(), SOURCE);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn a_damaged_copy_is_not_used_but_can_be_erased() {
    let (directory, path, mut document) = fixture(SOURCE);
    document.overwrite(FileOffset::new(0), b"o").unwrap();
    stopped(&mut document);
    let copy = unfinished_files(&path).unwrap().remove(1);
    fs::write(&copy, b"originaX").unwrap();
    let recovery = Recovery::open(&path).unwrap();
    assert!(recovery.verify_edit().is_err());
    recovery.erase().unwrap();
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn a_record_without_its_copy_can_be_erased() {
    let (directory, path, mut document) = fixture(SOURCE);
    document.overwrite(FileOffset::new(0), b"o").unwrap();
    stopped(&mut document);
    fs::remove_file(unfinished_files(&path).unwrap().remove(1)).unwrap();
    assert_eq!(unfinished_files(&path).unwrap().len(), 1);
    let recovery = Recovery::open(&path).unwrap();
    assert!(recovery.review().is_err());
    recovery.erase().unwrap();
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

/// An exchange that is taken back moves the change time of the original and
/// nothing else. Its bytes decide then.
#[cfg(unix)]
#[test]
fn a_moved_change_time_needs_the_same_bytes_outside_the_edit() {
    use std::os::unix::fs::MetadataExt;

    for other in [false, true] {
        let (_directory, path, mut document) = fixture(SOURCE);
        document.overwrite(FileOffset::new(2), b"XY").unwrap();
        stopped(&mut document);
        let before = fs::metadata(&path).unwrap();
        let time = |metadata: &fs::Metadata| (metadata.ctime(), metadata.ctime_nsec());
        while time(&fs::metadata(&path).unwrap()) == time(&before) {
            std::thread::sleep(std::time::Duration::from_millis(5));
            if other {
                fs::write(&path, b"original").unwrap();
            }
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(before.modified().unwrap())
                .unwrap();
        }
        let recovery = Recovery::open(&path).unwrap();
        assert_eq!(
            recovery.state().unwrap(),
            RecoveryState::SourceChanged,
            "the command line keeps its strict answer"
        );
        let review = recovery.review().unwrap();
        assert_eq!(review.state, UnfinishedState::Ready);
        assert_eq!(review.edits.unwrap(), [edit(2, 2, b"XY")]);
        assert_eq!(recovery.verify_edit().is_err(), other);
    }
}

#[test]
fn a_checkpoint_gives_its_changes_only_for_its_own_file() {
    let (_directory, path, mut document) = fixture(SOURCE);
    document.overwrite(FileOffset::new(0), b"O").unwrap();
    document.delete(FileOffset::new(1), 2).unwrap();
    document.insert_fill(FileOffset::new(4), 2, b'!').unwrap();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected a staged save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    // A crash keeps the files that a dropped job removes.
    let kept = unfinished_files_of_a_running_save(&path);
    drop(job);
    for (index, name) in kept.iter().enumerate() {
        fs::rename(path.with_file_name(format!("kept-{index}")), name).unwrap();
    }
    let recovery = Recovery::open(&path).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::CheckpointReady);
    let review = recovery.review().unwrap();
    assert_eq!(review.state, UnfinishedState::Ready);
    assert_eq!(review.edits.unwrap(), [edit(1, 2, b""), edit(6, 0, b"!!")]);
    drop(recovery);
    fs::write(&path, b"other bytes").unwrap();
    let recovery = Recovery::open(&path).unwrap();
    let review = recovery.review().unwrap();
    assert_eq!(review.state, UnfinishedState::SourceChanged);
    assert!(review.edits.is_none());
    recovery.erase().unwrap();
    assert!(!recovery_pending(&path).unwrap());
}

#[test]
fn a_save_that_reached_the_file_needs_no_question() {
    let (_directory, path, mut document) = fixture(SOURCE);
    document.overwrite(FileOffset::new(0), b"o").unwrap();
    with_fault(Fault::Reopen, || {
        assert!(save_document(&mut document).is_err());
    });
    assert_eq!(fs::read(&path).unwrap(), b"original");
    let recovery = Recovery::open(&path).unwrap();
    assert_eq!(recovery.review().unwrap().state, UnfinishedState::Saved);
    recovery.clear().unwrap();
    assert!(unfinished_files(&path).unwrap().is_empty());
}

#[test]
fn files_without_recorded_ranges_are_compared() {
    let compared = |old: &[u8], new: &[u8]| {
        let directory = tempfile::tempdir().unwrap();
        let paths = ["old", "new"].map(|name| directory.path().join(name));
        fs::write(&paths[0], old).unwrap();
        fs::write(&paths[1], new).unwrap();
        let [mut old, mut new] = paths.map(|path| FileSource::open(path).unwrap());
        compare(&mut old, &mut new).unwrap().unwrap()
    };
    assert!(compared(b"abcdef", b"abcdef").is_empty());
    assert_eq!(compared(b"abcdef", b"aXYdeZ"), [[[1, 2]; 2], [[5, 1]; 2]]);
    assert_eq!(compared(b"abcdef", b"abXXcdef"), [[[2, 0], [2, 2]]]);
    assert_eq!(compared(b"abcdef", b"abef"), [[[2, 2], [2, 0]]]);
    assert_eq!(compared(b"aaaa", b"aa"), [[[2, 2], [2, 0]]]);
    assert_eq!(compared(b"", b"ab"), [[[0, 0], [0, 2]]]);
    // Longer than one read, with a change on each side of the boundary.
    let old = vec![0; MAX_READ_BYTES + 8];
    let mut new = old.clone();
    new[MAX_READ_BYTES - 1..=MAX_READ_BYTES].fill(1);
    let start = MAX_READ_BYTES as u64 - 1;
    assert_eq!(compared(&old, &new), [[[start, 2]; 2]]);
    new.insert(4, 7);
    let length = MAX_READ_BYTES as u64 - 3;
    assert_eq!(compared(&old, &new), [[[4, length], [4, length + 1]]]);
}

#[test]
fn long_changes_are_cut_to_the_size_of_one_edit() {
    let long = vec![1; MAX_EDIT_BYTES + 3];
    let cut = pieces(vec![(5, long.len() as u64, long.clone())]).unwrap();
    assert_eq!(cut.len(), 2);
    assert_eq!(cut[1], edit(5 + MAX_EDIT_BYTES as u64, 3, &[1; 3]));
    assert!(pieces(vec![(5, 0, long)]).is_none());
    assert!(pieces(vec![(0, 0, vec![0; MAX_PENDING_BYTES + 1])]).is_none());
}

#[test]
fn an_unreadable_record_moves_to_a_name_of_its_own() {
    let (directory, path, mut document) = fixture(SOURCE);
    document.overwrite(FileOffset::new(0), b"o").unwrap();
    stopped(&mut document);
    let record = unfinished_files(&path).unwrap().remove(0);
    fs::write(&record, b"not a record").unwrap();
    assert!(Recovery::open(&path).is_err());
    assert_eq!(unfinished_files(&path).unwrap(), [record]);
    let aside = set_record_aside(&path).unwrap();
    assert_eq!(fs::read(&aside).unwrap(), b"not a record");
    assert!(!recovery_pending(&path).unwrap());
    assert!(set_record_aside(&path).is_err());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
}
