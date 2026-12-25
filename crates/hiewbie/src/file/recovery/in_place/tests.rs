use super::*;
use crate::file::{
    Recovery, SaveJob, SaveStart, recovery_pending, save_document, save_faults::with_fault,
};
use tempfile::TempDir;

const LEN: u64 = MIN_FILE_BYTES + 5;
const FIRST: u64 = 0x1000;
const LAST: u64 = LEN - 3;

/// A directory on a file system that takes in-place saves. In a container the
/// temporary directory is on overlayfs, but `/dev/shm` is a tmpfs.
fn directory() -> TempDir {
    let directory = tempfile::tempdir().unwrap();
    #[cfg(target_os = "linux")]
    if !survives_opening(&File::open(directory.path()).unwrap()) {
        return tempfile::tempdir_in("/dev/shm").unwrap();
    }
    directory
}

/// A large file with one byte changed near its start and three at its end.
fn fixture() -> (TempDir, PathBuf, Document<FileSource>) {
    let directory = directory();
    let path = directory.path().join("large.bin");
    let mut file = File::create(&path).unwrap();
    file.set_len(LEN).unwrap();
    write_all_at(&mut file, FIRST, b"old").unwrap();
    write_all_at(&mut file, LAST, b"end").unwrap();
    drop(file);
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(FIRST), b"O").unwrap();
    document.overwrite(FileOffset::new(LAST), b"END").unwrap();
    (directory, path, document)
}

fn bytes(path: &Path) -> (Vec<u8>, Vec<u8>) {
    let mut file = File::open(path).unwrap();
    assert_eq!(file.metadata().unwrap().len(), LEN);
    let (mut first, mut last) = (vec![0; 3], vec![0; 3]);
    read_exact_at(&mut file, FIRST, &mut first).unwrap();
    read_exact_at(&mut file, LAST, &mut last).unwrap();
    (first, last)
}

fn pair(first: &str, last: &str) -> (Vec<u8>, Vec<u8>) {
    (first.into(), last.into())
}

fn entries(directory: &TempDir) -> usize {
    fs::read_dir(directory.path()).unwrap().count()
}

fn id(path: &Path) -> FileId {
    FileId::read(&File::open(path).unwrap()).unwrap()
}

fn staged(document: &mut Document<FileSource>) -> SaveJob {
    let SaveStart::Staging(mut job) = SaveJob::begin(document, false).unwrap() else {
        panic!("expected an active save");
    };
    while !job.is_staged() {
        job.step(document).unwrap();
    }
    job
}

/// Stop the save at `point` and return the record that it leaves.
fn interrupted(point: Fault) -> (TempDir, PathBuf, Recovery) {
    let (directory, path, mut document) = fixture();
    let error = with_fault(point, || save_document(&mut document).unwrap_err());
    assert!(matches!(error, SaveError::RecoveryRetained(_)), "{error}");
    assert!(document.is_dirty());
    drop(document);
    let recovery = Recovery::open(&path).unwrap();
    assert_eq!(recovery.lengths(), (LEN, LEN));
    (directory, path, recovery)
}

#[test]
fn a_large_file_keeps_its_place_and_only_the_changed_bytes_are_written() {
    let (directory, path, mut document) = fixture();
    let before = id(&path);
    let opened = fs::metadata(&path).unwrap().modified().unwrap();
    let saved = save_document(&mut document).unwrap();
    assert_eq!(id(&path), before);
    assert_eq!(bytes(&path), pair("Old", "END"));
    assert_eq!(entries(&directory), 1);
    document.rebase(saved);
    assert!(!document.is_dirty());
    document.overwrite(FileOffset::new(FIRST), b"o").unwrap();
    let saved = save_document(&mut document).unwrap();
    assert_eq!(id(&path), before);
    assert_eq!(bytes(&path), pair("old", "END"));
    // Leaving the file restores the time from before the first save.
    saved.restore_modified_on_close().unwrap();
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), opened);
}

#[test]
fn another_length_and_a_small_file_use_a_replacement() {
    let (directory, path, mut document) = fixture();
    let before = id(&path);
    document.insert_fill(FileOffset::new(4), 1, 0xa5).unwrap();
    save_document(&mut document).unwrap();
    assert_ne!(id(&path), before);
    assert_eq!(fs::metadata(&path).unwrap().len(), LEN + 1);
    assert_eq!(entries(&directory), 1);

    let small = directory.path().join("small.bin");
    fs::write(&small, b"small").unwrap();
    let before = id(&small);
    let mut document = Document::new(FileSource::open(&small).unwrap());
    document.overwrite(FileOffset::new(0), b"S").unwrap();
    save_document(&mut document).unwrap();
    assert_ne!(id(&small), before);
    assert_eq!(fs::read(&small).unwrap(), b"Small");
}

/// Writing clears these bits, and a replacement sets them again.
#[cfg(unix)]
#[test]
fn a_set_user_id_program_is_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let (_directory, path, _) = fixture();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o4755)).unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document.overwrite(FileOffset::new(FIRST), b"O").unwrap();
    let before = id(&path);
    save_document(&mut document).unwrap();
    assert_ne!(id(&path), before);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o7777,
        0o4755
    );
}

/// Overlayfs copies such a file when it is opened for writing (#1335). The
/// workflow mounts one and names a file that only the lower layer has.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs HIEWBIE_OVERLAY_FILE, a large file of a lower overlay layer"]
fn a_large_file_of_a_lower_overlay_layer_is_saved() {
    let path = PathBuf::from(std::env::var_os("HIEWBIE_OVERLAY_FILE").unwrap());
    let mut document = Document::new(FileSource::open(&path).unwrap());
    assert!(document.source().len() >= MIN_FILE_BYTES);
    for byte in [b"Y", b"Z"] {
        document.overwrite(FileOffset::new(FIRST), byte).unwrap();
        let saved = save_document(&mut document).unwrap();
        document.rebase(saved);
        assert!(!document.is_dirty());
        let mut stored = [0];
        read_exact_at(&mut File::open(&path).unwrap(), FIRST, &mut stored).unwrap();
        assert_eq!(&stored, byte);
        assert!(!recovery_pending(&path).unwrap());
    }
}

#[test]
fn a_canceled_save_leaves_the_file_and_no_record() {
    let (directory, path, mut document) = fixture();
    let job = staged(&mut document);
    assert!(recovery_pending(&path).unwrap());
    drop(job);
    assert!(!recovery_pending(&path).unwrap());

    let job = staged(&mut document);
    let publication = Publication::default();
    assert!(publication.cancel());
    assert!(matches!(
        job.commit_with_publication(&document, &publication, || panic!("published")),
        Err(SaveError::Canceled)
    ));
    assert_eq!(bytes(&path), pair("old", "end"));
    assert_eq!(entries(&directory), 1);
    assert!(document.is_dirty());
}

#[test]
fn a_failure_before_the_record_is_published_changes_nothing() {
    for point in [Fault::CheckpointSync, Fault::CheckpointPublish] {
        let (directory, path, mut document) = fixture();
        with_fault(point, || save_document(&mut document).unwrap_err());
        assert_eq!(bytes(&path), pair("old", "end"));
        assert_eq!(entries(&directory), 1);
        save_document(&mut document).unwrap();
        assert_eq!(bytes(&path), pair("Old", "END"));
    }
}

#[test]
fn a_file_that_changed_since_it_was_opened_is_not_written() {
    let (directory, path, mut document) = fixture();
    let job = staged(&mut document);
    let mut other = File::options().write(true).open(&path).unwrap();
    write_all_at(&mut other, FIRST, b"new").unwrap();
    other.sync_all().unwrap();
    drop(other);
    assert!(job.commit(&document).is_err());
    assert_eq!(bytes(&path), pair("new", "end"));
    assert_eq!(entries(&directory), 1);
}

#[test]
fn a_save_that_stopped_inside_the_file_can_be_copied_and_taken_back() {
    let (directory, path, recovery) = interrupted(Fault::InPlaceWrite);
    assert_eq!(bytes(&path), pair("Old", "end"));
    assert_eq!(recovery.state().unwrap(), RecoveryState::PartlyWritten);

    let copy = directory.path().join("copy.bin");
    assert_eq!(recovery.copy(&copy).unwrap(), RecoveryState::PartlyWritten);
    assert_eq!(bytes(&copy), pair("Old", "END"));

    let refused = recovery.clear().unwrap_err().to_string();
    assert!(refused.contains("--restore-original"), "{refused}");
    assert!(recovery_pending(&path).unwrap());

    let recovery = Recovery::open(&path).unwrap();
    recovery.restore_original().unwrap();
    assert_eq!(bytes(&path), pair("old", "end"));
    assert_eq!(recovery.state().unwrap(), RecoveryState::Prepared);
    let again = directory.path().join("again.bin");
    recovery.copy(&again).unwrap();
    assert_eq!(bytes(&again), pair("Old", "END"));
    assert_eq!(recovery.clear().unwrap(), RecoveryState::Prepared);
    assert!(!recovery_pending(&path).unwrap());
    assert_eq!(entries(&directory), 3);
}

/// The clock of a file system has steps, so a write can leave the file with the
/// times of the original revision.
#[test]
fn a_file_with_new_bytes_is_not_the_original_revision() {
    for (point, bytes) in [
        (Fault::InPlaceWrite, pair("Old", "end")),
        (Fault::InPlaceSync, pair("Old", "END")),
    ] {
        let (_directory, path, recovery) = interrupted(point);
        let super::super::RecoveryRecord::InPlace(mut record) = recovery.0 else {
            panic!("expected the record of an in-place save");
        };
        assert_eq!(self::bytes(&path), bytes);
        let metadata = fs::metadata(&path).unwrap();
        record.header.source.fingerprint = Fingerprint::read(&metadata).unwrap();
        assert!(!record.report().unwrap().original_revision);
    }
}

#[test]
fn a_save_that_stopped_after_its_last_write_is_complete() {
    let (directory, path, recovery) = interrupted(Fault::InPlaceSync);
    assert_eq!(recovery.state().unwrap(), RecoveryState::Committed);
    assert_eq!(recovery.clear().unwrap(), RecoveryState::Committed);
    assert_eq!(bytes(&path), pair("Old", "END"));
    assert_eq!(entries(&directory), 1);
}

#[test]
fn a_record_is_not_applied_over_bytes_of_another_program() {
    let (directory, path, recovery) = interrupted(Fault::InPlaceWrite);
    let mut other = File::options().write(true).open(&path).unwrap();
    write_all_at(&mut other, LAST, b"XYZ").unwrap();
    drop(other);
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    assert!(recovery.restore_original().is_err());
    assert!(recovery.copy(&directory.path().join("copy.bin")).is_err());
    assert_eq!(bytes(&path), pair("Old", "XYZ"));
    assert_eq!(recovery.clear().unwrap(), RecoveryState::SourceChanged);
    assert_eq!(entries(&directory), 1);
}

#[test]
fn a_replaced_file_does_not_receive_the_original_bytes() {
    let (_directory, path, recovery) = interrupted(Fault::InPlaceWrite);
    let moved = path.with_extension("moved");
    fs::rename(&path, &moved).unwrap();
    fs::copy(&moved, &path).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    assert!(recovery.restore_original().is_err());
    assert_eq!(bytes(&path), pair("Old", "end"));
}

#[test]
fn a_damaged_record_is_refused() {
    let (_directory, path, recovery) = interrupted(Fault::InPlaceWrite);
    drop(recovery);
    let journal = journal_path(&path).unwrap();
    let whole = fs::read(&journal).unwrap();
    for position in [PREFIX_LEN - 1, PREFIX_LEN + 3, whole.len() - DIGEST_LEN - 1] {
        let mut damaged = whole.clone();
        damaged[position] ^= 1;
        fs::write(&journal, damaged).unwrap();
        assert!(Recovery::open(&path).is_err(), "byte {position}");
    }
    for len in [MAGIC.len(), PREFIX_LEN + DIGEST_LEN, whole.len() - 1] {
        fs::write(&journal, &whole[..len]).unwrap();
        assert!(Recovery::open(&path).is_err(), "length {len}");
    }
    assert_eq!(bytes(&path), pair("Old", "end"));
}
