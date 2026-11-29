use super::*;
use std::{
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const SOURCE: &[u8] = b"original";
const STAGED: &[u8] = b"or!!iginal";

#[cfg(unix)]
#[test]
fn pending_replacement_releases_the_record_lock_with_a_duplicate_descriptor_alive() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    fs::write(&source, SOURCE).unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document.insert_fill(FileOffset::new(2), 2, b'!').unwrap();
    let mut temporary = tempfile::Builder::new()
        .prefix(STAGE_PREFIX)
        .rand_bytes(STAGE_RANDOM_BYTES)
        .tempfile_in(directory.path())
        .unwrap();
    temporary.write_all(STAGED).unwrap();
    let pending =
        PendingReplacement::arm(temporary, &document, Sha256::digest(STAGED).into()).unwrap();

    // A subprocess can temporarily inherit the same open description during fork.
    let duplicate = pending.record_file.0.try_clone().unwrap();
    assert!(matches!(
        Recovery::open(&source),
        Err(SaveError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock
    ));
    drop(pending);
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::Prepared);
    let output = directory.path().join("recovered.bin");
    recovery.copy(&output).unwrap();
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_eq!(fs::read(output).unwrap(), STAGED);
    drop(duplicate);
}

#[test]
fn interruptible_save_child() {
    let Some(directory) = std::env::var_os("HIEWBIE_TEST_RECOVERY_DIRECTORY") else {
        return;
    };
    let directory = PathBuf::from(directory);
    let source = directory.join("source.bin");
    let mut document = Document::new(FileSource::open(source).unwrap());
    document.insert_fill(FileOffset::new(2), 2, b'!').unwrap();
    let mut temporary = tempfile::Builder::new()
        .prefix(STAGE_PREFIX)
        .rand_bytes(STAGE_RANDOM_BYTES)
        .tempfile_in(&directory)
        .unwrap();
    temporary.write_all(STAGED).unwrap();
    #[cfg(windows)]
    let temporary = super::super::normalize_temporary_attributes(temporary).unwrap();
    temporary.as_file().sync_all().unwrap();
    let pending =
        PendingReplacement::arm(temporary, &document, Sha256::digest(STAGED).into()).unwrap();
    if std::env::var_os("HIEWBIE_TEST_RECOVERY_AFTER_RENAME").is_some() {
        pending
            .replace(document.source(), |_, from, to| fs::rename(from, to))
            .unwrap();
    }
    fs::write(directory.join("ready"), []).unwrap();
    // Parent kills the process with the recovery lock and bindings intact.
    thread::sleep(Duration::from_secs(30));
    assert!(pending.journal.exists());
}

struct RunningChild(Child);

impl Drop for RunningChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn interrupt(directory: &Path, committed: bool) {
    let source = directory.join("source.bin");
    fs::write(&source, SOURCE).unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "file::recovery::tests::interruptible_save_child"])
        .env("HIEWBIE_TEST_RECOVERY_DIRECTORY", directory)
        .env_remove("HIEWBIE_TEST_RECOVERY_AFTER_RENAME")
        .stdout(Stdio::null());
    if committed {
        command.env("HIEWBIE_TEST_RECOVERY_AFTER_RENAME", "1");
    }
    let mut child = RunningChild(command.spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(8);
    while !directory.join("ready").exists() && Instant::now() < deadline {
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "interruption fixture exited before its ready marker"
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert!(directory.join("ready").exists());
    let result = Recovery::open(&source);
    assert!(
        matches!(result, Err(SaveError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock)
    );
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
}

#[test]
fn interrupted_replacement_reconciles_both_sides_of_the_commit_point() {
    for committed in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        interrupt(directory.path(), committed);
        let source = directory.path().join("source.bin");
        let original = if committed { STAGED } else { SOURCE };
        let state = if committed {
            RecoveryState::Committed
        } else {
            RecoveryState::Prepared
        };
        assert_eq!(&fs::read(&source).unwrap(), original);
        let recovery = Recovery::open(&source).unwrap();
        assert_eq!(recovery.state().unwrap(), state);
        assert_eq!(
            recovery.record.ranges.as_deref(),
            Some(&[[[2, 0], [2, 2]]][..])
        );
        assert_eq!(recovery.lengths(), (8, 10));
        let read_back = directory.path().join("existing.bin");
        fs::write(&read_back, b"do not replace").unwrap();
        assert!(recovery.copy(&source).is_err());
        assert!(recovery.copy(&read_back).is_err());
        assert_eq!(fs::read(&read_back).unwrap(), b"do not replace");
        let output = directory.path().join("verified.bin");
        assert_eq!(recovery.copy(&output).unwrap(), state);
        assert_eq!(fs::read(output).unwrap(), STAGED);
        assert_eq!(recovery.clear().unwrap(), state);
        assert!(!recovery_pending(&source).unwrap());
        assert_eq!(&fs::read(&source).unwrap(), original);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 4);
    }
}

#[test]
fn interrupted_replacement_does_not_claim_an_external_same_mtime_write_was_untouched() {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), false);
    let source = directory.path().join("source.bin");
    let modified = fs::metadata(&source).unwrap().modified().unwrap();
    #[cfg(windows)]
    thread::sleep(Duration::from_millis(25));
    fs::write(&source, b"external").unwrap();
    File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_modified(modified)
        .unwrap();

    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    let output = directory.path().join("verified.bin");
    assert_eq!(
        recovery.copy(&output).unwrap(),
        RecoveryState::SourceChanged
    );
    assert_eq!(fs::read(output).unwrap(), STAGED);
    assert_eq!(fs::read(&source).unwrap(), b"external");
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), modified);
}

#[cfg(windows)]
#[test]
fn legacy_windows_record_still_recovers_bytes_with_uncertain_source_revision() {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), false);
    let source = directory.path().join("source.bin");
    let journal = journal_path(&source).unwrap();
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    assert!(
        record["source"]
            .as_object_mut()
            .unwrap()
            .remove("change_time")
            .is_some()
    );
    record["version"] = 1.into();
    fs::write(journal, serde_json::to_vec(&record).unwrap()).unwrap();

    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    let output = directory.path().join("verified.bin");
    assert_eq!(
        recovery.copy(&output).unwrap(),
        RecoveryState::SourceChanged
    );
    assert_eq!(fs::read(output).unwrap(), STAGED);
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
}

#[test]
fn corrupt_record_or_payload_cannot_publish_or_remove_any_bytes() {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), false);
    let source = directory.path().join("source.bin");
    let output = directory.path().join("output");
    let recovery = Recovery::open(&source).unwrap();
    let journal = recovery.journal.clone();
    let stage = journal.with_file_name(&recovery.record.staged_name);
    drop(recovery);

    fs::write(&stage, [0_u8; STAGED.len()]).unwrap();
    let recovery = Recovery::open(&source).unwrap();
    assert!(recovery.state().is_err());
    assert!(recovery.copy(&output).is_err());
    assert!(recovery.clear().is_err());
    assert!(stage.exists());
    assert!(!output.exists());

    fs::write(&journal, vec![b' '; MAX_RECORD_BYTES as usize + 1]).unwrap();
    assert!(Recovery::open(&source).is_err());
    fs::write(&journal, b"{\"version\":1").unwrap();
    assert!(Recovery::open(&source).is_err());
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
}

#[test]
fn an_unreadable_record_cannot_claim_that_the_committed_bytes_were_not_written() {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), true);
    let source = directory.path().join("source.bin");
    let journal = journal_path(&source).unwrap();
    fs::write(&journal, b"{\"version\":1").unwrap();

    let error = Recovery::open(&source).err().unwrap();
    assert!(!error.to_string().contains("before replacement"));
    assert_eq!(fs::read(source).unwrap(), STAGED);
    assert!(journal.exists());
}
