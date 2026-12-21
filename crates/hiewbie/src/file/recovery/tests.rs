use super::*;
use crate::file::{
    SaveCommit, SaveJob, save_document,
    save_faults::{Fault, pause_at},
};
use std::{
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const SOURCE: &[u8] = b"original";
const STAGED: &[u8] = b"or!!iginal";

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    windows
))]
mod reservation;
mod volume;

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
        PendingReplacement::arm(temporary, &document, Sha256::digest(STAGED).into(), None).unwrap();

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
    let boundary = std::env::var("HIEWBIE_TEST_RECOVERY_PAUSE").unwrap();
    let directory = PathBuf::from(directory);
    if boundary == "after-recovery-copy" {
        let recovery = Recovery::open(&directory.join("source.bin")).unwrap();
        recovery.copy(&directory.join("first.bin")).unwrap();
        // Keep the record locked until the parent interrupts us before Clear.
        fs::write(directory.join("ready"), []).unwrap();
        thread::sleep(Duration::from_secs(30));
        panic!("supervisor did not terminate the recovery fixture");
    }
    pause_save(&directory, &boundary);
}

/// Save `source.bin` in `directory` and stop at `boundary` until terminated.
fn pause_save(directory: &Path, boundary: &str) -> ! {
    let source = directory.join("source.bin");
    let mut document = Document::new(FileSource::open(source).unwrap());
    let fault = match boundary {
        "checkpoint-mixed" => {
            document.overwrite(FileOffset::new(0), b"O").unwrap();
            document.delete(FileOffset::new(1), 2).unwrap();
            document.insert_fill(FileOffset::new(4), 2, b'!').unwrap();
            document.overwrite(FileOffset::new(7), b"X").unwrap();
            Fault::CheckpointSealed
        }
        "checkpoint-whole" => {
            document.overwrite(FileOffset::new(0), b"REPLACED").unwrap();
            Fault::CheckpointSealed
        }
        "spilled-before-replace" | "spilled-shifted-before-replace" => {
            crate::file::spill::spill_edits(&mut document, directory.join("state").join("spill"));
            if boundary == "spilled-shifted-before-replace" {
                crate::file::spill::shift_spilled_edits(&mut document);
            }
            Fault::Replace
        }
        "after-checkpoint" => Fault::CheckpointSealed,
        "before-checkpoint-sync" => Fault::CheckpointSync,
        "before-checkpoint-publish" => Fault::CheckpointPublish,
        "during-staging" => Fault::StageChunkWritten,
        "before-metadata" => Fault::MetadataApply,
        "before-metadata-sync" => Fault::MetadataSync,
        "before-replace" => Fault::Replace,
        #[cfg(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            windows
        ))]
        "before-link" => Fault::BeforeLink,
        #[cfg(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            windows
        ))]
        "after-link" => Fault::AfterLink,
        "before-replaced-sync" => Fault::ReplacedSync,
        "before-reopen" => Fault::Reopen,
        "after-save" | "after-copy" => {
            document.insert_fill(FileOffset::new(2), 2, b'!').unwrap();
            if boundary == "after-save" {
                save_document(&mut document).unwrap();
            } else {
                let copy = directory.join("copies").join("copy.bin");
                let mut job = SaveJob::begin_copy(&document, &copy, false).unwrap();
                while !job.is_staged() {
                    job.step(&mut document).unwrap();
                }
                assert!(matches!(job.commit(&document), Ok(SaveCommit::Copy(_))));
            }
            fs::write(directory.join("ready"), []).unwrap();
            thread::sleep(Duration::from_secs(30));
            panic!("supervisor did not terminate the saved fixture");
        }
        other => panic!("unknown interruption boundary {other}"),
    };
    if !boundary.starts_with("checkpoint-") && !boundary.starts_with("spilled-") {
        document.insert_fill(FileOffset::new(2), 2, b'!').unwrap();
    }
    pause_at(fault, directory.join("ready"));
    #[cfg(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        windows
    ))]
    if matches!(boundary, "before-link" | "after-link") {
        crate::file::save_faults::without_exchange(|| save_document(&mut document)).unwrap();
        panic!("save fixture did not pause around the link");
    }
    save_document(&mut document).unwrap();
    panic!("save fixture did not pause");
}

/// Prepare, verify, or check one restart case. Without the guest's
/// environment this test does nothing. The VM loses power after the prepare
/// and verify phases. `build/power_cut.py` lists the boundaries that the
/// Linux and FreeBSD drivers run; `verify_restart` rejects any other.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
#[test]
fn restart_durability_case() {
    let Some(directory) = std::env::var_os("HIEWBIE_TEST_RESTART_DIRECTORY") else {
        return;
    };
    let directory = PathBuf::from(directory);
    let boundary = std::env::var("HIEWBIE_TEST_RESTART_BOUNDARY").unwrap();
    let publication =
        std::env::var("HIEWBIE_TEST_RESTART_PUBLICATION").unwrap_or_else(|_| "exchange".to_owned());
    let fallback = match publication.as_str() {
        "exchange" => false,
        "fallback" => true,
        other => panic!("unknown restart publication {other}"),
    };
    // Every FreeBSD save takes the fallback, so an exchange case would be mislabeled.
    assert!(
        fallback || cfg!(not(target_os = "freebsd")),
        "FreeBSD has no exchange"
    );
    let source = directory.join("source.bin");
    let original = if boundary == "during-staging" {
        SOURCE.repeat(MAX_READ_BYTES / SOURCE.len() + 1)
    } else {
        SOURCE.to_vec()
    };
    let mut staged = original.clone();
    staged.splice(2..2, *b"!!");
    match std::env::var("HIEWBIE_TEST_RESTART_PHASE")
        .unwrap()
        .as_str()
    {
        "prepare" => {
            fs::create_dir(&directory).unwrap();
            // Recovery copies go to another directory than the record.
            fs::create_dir(recovered_path(&directory).parent().unwrap()).unwrap();
            fs::create_dir(directory.join("copies")).unwrap();
            fs::write(&source, &original).unwrap();
            File::open(&source).unwrap().sync_all().unwrap();
            // Sync every new entry, including the case directory's own.
            sync_directory(&source).unwrap();
            sync_directory(&directory).unwrap();
            sync_directory(&directory.join("copies").join("entry")).unwrap();
            // Report the fallback reservation, so that the host can record
            // which publication path reached the boundary. FreeBSD has no
            // exchange, so its saves always take the reservation.
            let reserved = || println!("HIEWBIE_RESTART_PUBLICATION fallback");
            crate::file::save_faults::with_action(Fault::BeforeCapture, reserved, || {
                // `pause_save` disables the exchange itself before linking.
                if fallback && boundary != "before-link" {
                    crate::file::save_faults::without_exchange(|| {
                        pause_save(&directory, &boundary);
                    });
                } else {
                    pause_save(&directory, &boundary);
                }
            });
        }
        "verify" => verify_restart(&directory, &boundary, fallback, &original, &staged),
        "check" => check_restart(&directory, &boundary, &original, &staged),
        other => panic!("unknown restart phase {other}"),
    }
}

/// Which version the source path holds. While the fallback reservation holds
/// the original, the path is vacant.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn restart_source(
    directory: &Path,
    boundary: &str,
    original: &[u8],
    staged: &[u8],
) -> &'static str {
    match fs::read(directory.join("source.bin")) {
        Ok(bytes) if bytes == original => "original",
        Ok(bytes) if bytes == staged => "replacement",
        Ok(_) => panic!("{boundary}: the source holds neither the original nor the replacement"),
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && reservations(directory).iter().any(|reservation| {
                    fs::read(reservation.join("original")).is_ok_and(|bytes| bytes == original)
                }) =>
        {
            "reserved"
        }
        Err(error) => panic!("{boundary}: the source cannot be read: {error}"),
    }
}

/// Fallback reservation directories in the case directory.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn reservations(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(RESERVE_PREFIX)
        })
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn recovered_path(directory: &Path) -> PathBuf {
    directory.with_file_name("recovered").join("recovered.bin")
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn verify_restart(
    directory: &Path,
    boundary: &str,
    fallback: bool,
    original: &[u8],
    staged: &[u8],
) {
    let source = directory.join("source.bin");
    // A record that was never published cannot name its scratch files, so a
    // cut before publication can leave them behind for the user to delete.
    let (stages, checkpoints, _) = scratch(directory);
    let reserved = reservations(directory);
    let side = restart_source(directory, boundary, original, staged);
    let recovery = match Recovery::open(&source) {
        Ok(recovery) => Some(recovery),
        Err(SaveError::Io(error)) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => panic!("{boundary}: the record cannot be opened: {error}"),
    };
    let state = recovery.as_ref().map(|recovery| recovery.state().unwrap());
    // What each boundary has made durable before the power cut. Boundaries
    // before publication and Save Copy As do not depend on its path.
    let allowed: &[(&str, Option<RecoveryState>)] = match (fallback, boundary) {
        (_, "before-checkpoint-sync" | "before-checkpoint-publish") => &[("original", None)],
        (_, "after-checkpoint" | "during-staging") => {
            &[("original", Some(RecoveryState::CheckpointReady))]
        }
        (_, "before-replace") => &[("original", Some(RecoveryState::Prepared))],
        // The exchange is not durable until the next sync.
        (false, "before-replaced-sync") => &[
            ("original", Some(RecoveryState::Prepared)),
            ("replacement", Some(RecoveryState::Committed)),
        ],
        // The reservation and its directory syncs precede the link.
        (true, "before-link") => &[("reserved", Some(RecoveryState::SourceChanged))],
        // The fallback syncs the directory after the link, before it returns.
        (_, "before-reopen") | (true, "before-replaced-sync") => {
            &[("replacement", Some(RecoveryState::Committed))]
        }
        // A completed save has removed its record durably.
        (_, "after-save") => &[("replacement", None)],
        (_, "after-copy") => &[("original", None)],
        (_, other) => panic!("unknown restart boundary {other}"),
    };
    assert!(
        allowed.contains(&(side, state)),
        "{boundary}: unexpected {side} source with record {state:?}"
    );
    if boundary == "after-copy" {
        let copy = fs::read(directory.join("copies").join("copy.bin"));
        assert_eq!(copy.unwrap(), staged, "the completed copy was lost");
    }
    let record = state.map_or_else(|| "absent".to_owned(), |state| format!("{state:?}"));
    // Make the outcome durable before recovery changes anything, so the check
    // phase knows what the copy and clear below must have left behind.
    let note = directory.join("verified");
    fs::write(&note, format!("{side} {record}")).unwrap();
    File::open(&note).unwrap().sync_all().unwrap();
    sync_directory(&note).unwrap();
    if let Some(recovery) = recovery {
        let output = recovered_path(directory);
        assert_eq!(recovery.copy(&output).unwrap(), state.unwrap());
        assert_eq!(fs::read(&output).unwrap(), staged, "{boundary}");
        let reserved_original = recovery.reserved_original().unwrap();
        if side == "reserved" {
            // The terminal and --recovery offer this before Clear, which
            // refuses while the original is only in the reservation.
            assert_eq!(
                reserved_original.map(|original| original.place),
                Some(OriginalPlace::Reserved),
                "{boundary}"
            );
            recovery.restore_original().unwrap();
        }
        assert_eq!(recovery.clear().unwrap(), state.unwrap());
    }
    assert!(!recovery_pending(&source).unwrap());
    assert_eq!(
        restart_source(directory, boundary, original, staged),
        after_recovery(side).source,
        "{boundary}"
    );
    println!(
        "HIEWBIE_RESTART_RESULT boundary={boundary} source={side} record={record} \
         stages={} checkpoints={} reservations={}",
        stages.len(),
        checkpoints.len(),
        reserved.len()
    );
}

/// What recovery leaves behind, given what the source path held after the
/// power cut. Every expected leftover is decided here, so that a
/// change to recovery changes only this function. The host drivers only count
/// what remains.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
struct AfterRecovery<'a> {
    /// What the source path holds once recovery has finished.
    source: &'a str,
    /// A stage name may remain if it is a second link to the source.
    linked_stage: bool,
    /// Reservation directories may remain. Each may hold only the original
    /// and a link to the staged bytes.
    reservations: bool,
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn after_recovery(side: &str) -> AfterRecovery<'_> {
    AfterRecovery {
        // Before the fallback link the path is empty and the original is in
        // the reservation. Recovery moves it back before the copy.
        source: if side == "reserved" { "original" } else { side },
        // Clear removes the stage. After the fallback link it also removes
        // the stage name that the cut kept, as a completed save would.
        linked_stage: false,
        // Restore removes the reservation, and so does Clear after the link.
        reservations: false,
    }
}

/// After a second power cut, the recovery copy and the cleared record from
/// the verify phase must both be durable.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn check_restart(directory: &Path, boundary: &str, original: &[u8], staged: &[u8]) {
    let note = fs::read_to_string(directory.join("verified")).unwrap();
    let (side, record) = note.split_once(' ').unwrap();
    let expected = after_recovery(side);
    let source = directory.join("source.bin");
    assert_eq!(
        restart_source(directory, boundary, original, staged),
        expected.source,
        "{boundary}"
    );
    assert!(
        !recovery_pending(&source).unwrap(),
        "{boundary}: the cleared record returned"
    );
    let (stages, checkpoints, records) = scratch(directory);
    assert!(records.is_empty(), "{boundary}: {records:?}");
    let recovered = fs::read(recovered_path(directory));
    if record == "absent" {
        assert!(recovered.is_err(), "{boundary}: unexpected recovery copy");
    } else {
        assert_eq!(
            recovered.unwrap(),
            staged,
            "{boundary}: the recovery copy was lost"
        );
        // A record names its stage, so no other stage may survive Clear.
        let source_id = Handle::from_path(&source).ok();
        for stage in &stages {
            let linked = expected.linked_stage
                && source_id.is_some()
                && Handle::from_path(directory.join(stage)).ok() == source_id;
            assert!(linked, "{boundary}: the cleared stage {stage} returned");
        }
    }
    let reserved = reservations(directory);
    assert!(
        expected.reservations || reserved.is_empty(),
        "{boundary}: {reserved:?}"
    );
    for reservation in &reserved {
        for entry in fs::read_dir(reservation).unwrap() {
            let entry = entry.unwrap();
            let expected = match entry.file_name().to_str() {
                Some("original") => original,
                Some("ready") => staged,
                _ => panic!("{boundary}: unexpected {}", entry.path().display()),
            };
            assert_eq!(fs::read(entry.path()).unwrap(), expected, "{boundary}");
        }
    }
    println!(
        "HIEWBIE_RESTART_CHECK boundary={boundary} stages={} checkpoints={} reservations={}",
        stages.len(),
        checkpoints.len(),
        reserved.len()
    );
}

struct RunningChild(Child);

impl Drop for RunningChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn interrupt(directory: &Path, boundary: &str) {
    let source = directory.join("source.bin");
    let bytes = if boundary == "during-staging" {
        SOURCE.repeat(MAX_READ_BYTES / SOURCE.len() + 1)
    } else {
        SOURCE.to_vec()
    };
    fs::write(&source, bytes).unwrap();
    interrupt_process(directory, boundary);
}

fn interrupt_process(directory: &Path, boundary: &str) {
    let source = directory.join("source.bin");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "file::recovery::tests::interruptible_save_child"])
        .env("HIEWBIE_TEST_RECOVERY_DIRECTORY", directory)
        .env("HIEWBIE_TEST_RECOVERY_PAUSE", boundary)
        .stdout(Stdio::null());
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
    if boundary.starts_with("before-checkpoint-") {
        // No record is published yet, so none is found or locked.
        assert!(
            matches!(&result, Err(SaveError::Io(error)) if error.kind() == io::ErrorKind::NotFound),
            "{:?}",
            result.err()
        );
    } else {
        assert!(
            matches!(result, Err(SaveError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock)
        );
    }
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
}

/// A process killed while it saves edits partly kept on disk (ADR 0017)
/// leaves the original file, a recovery record with the exact bytes, and no
/// spill file.
#[test]
fn an_interrupted_save_of_spilled_edits_recovers_the_exact_bytes() {
    check_spilled_recovery(
        "spilled-before-replace",
        crate::file::spill::spill_expected(),
    );
}

#[test]
fn an_interrupted_save_of_shifted_spilled_edits_recovers_every_byte() {
    check_spilled_recovery(
        "spilled-shifted-before-replace",
        crate::file::spill::shifted_expected(),
    );
}

fn check_spilled_recovery(boundary: &str, expected: Vec<u8>) {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    fs::write(&source, crate::file::spill::spill_source()).unwrap();
    interrupt_process(directory.path(), boundary);
    let spill = directory.path().join("state").join("spill");
    assert_eq!(fs::read_dir(spill).unwrap().count(), 0);
    assert_eq!(
        fs::read(&source).unwrap(),
        crate::file::spill::spill_source()
    );
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::Prepared);
    let output = directory.path().join("recovered.bin");
    recovery.copy(&output).unwrap();
    assert_eq!(fs::metadata(&output).unwrap().len(), expected.len() as u64);
    assert_eq!(fs::read(output).unwrap(), expected);
    assert_eq!(
        fs::read(&source).unwrap(),
        crate::file::spill::spill_source()
    );
}

#[test]
fn a_second_interruption_after_recovery_copy_keeps_the_record_and_never_reapplies_the_edit() {
    for (boundary, state, on_disk) in [
        ("after-checkpoint", RecoveryState::CheckpointReady, SOURCE),
        ("before-replace", RecoveryState::Prepared, SOURCE),
        ("before-reopen", RecoveryState::Committed, STAGED),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        interrupt(root, boundary);
        let source = root.join("source.bin");
        let first = root.join("first.bin");
        let second = root.join("second.bin");
        assert_eq!(fs::read(&source).unwrap(), on_disk);
        fs::remove_file(root.join("ready")).unwrap();
        interrupt_process(root, "after-recovery-copy");
        assert_eq!(fs::read(&first).unwrap(), STAGED);
        assert!(recovery_pending(&source).unwrap());
        let recovery = Recovery::open(&source).unwrap();
        assert_eq!(recovery.state().unwrap(), state);
        assert_eq!(recovery.lengths(), (8, 10));
        assert!(matches!(
            recovery.copy(&first),
            Err(SaveError::Unsupported("the recovery output already exists"))
        ));
        assert_eq!(recovery.copy(&second).unwrap(), state);
        assert_eq!(recovery.clear().unwrap(), state);
        assert!(!recovery_pending(&source).unwrap());
        assert_eq!(fs::read(&source).unwrap(), on_disk);
        assert_eq!(fs::read(first).unwrap(), STAGED);
        assert_eq!(fs::read(second).unwrap(), STAGED);
        assert_eq!(fs::read_dir(root).unwrap().count(), 4);
    }
}

#[test]
fn early_checkpoint_replays_splices_and_clears_only_its_partial_stage() {
    for boundary in ["checkpoint-mixed", "during-staging"] {
        let directory = tempfile::tempdir().unwrap();
        interrupt(directory.path(), boundary);
        let source = directory.path().join("source.bin");
        let original = if boundary == "during-staging" {
            SOURCE.repeat(MAX_READ_BYTES / SOURCE.len() + 1)
        } else {
            SOURCE.to_vec()
        };
        let expected = if boundary == "during-staging" {
            let mut expected = original.clone();
            expected.splice(2..2, *b"!!");
            let stage = fs::read_dir(directory.path())
                .unwrap()
                .map(|entry| entry.unwrap())
                .find(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(STAGE_PREFIX)
                })
                .unwrap();
            assert_eq!(stage.metadata().unwrap().len(), MAX_READ_BYTES as u64);
            assert!(expected.len() > MAX_READ_BYTES);
            expected
        } else {
            b"Ogin!!aX".to_vec()
        };
        assert_eq!(fs::read(&source).unwrap(), original);
        let recovery = Recovery::open(&source).unwrap();
        assert_eq!(recovery.state().unwrap(), RecoveryState::CheckpointReady);
        assert_eq!(
            recovery.lengths(),
            (original.len() as u64, expected.len() as u64)
        );
        assert!(recovery.copy(&source).is_err());
        let output = directory.path().join("verified.bin");
        assert_eq!(
            recovery.copy(&output).unwrap(),
            RecoveryState::CheckpointReady
        );
        assert_eq!(fs::read(output).unwrap(), expected);
        assert_eq!(recovery.clear().unwrap(), RecoveryState::CheckpointReady);
        assert!(!recovery_pending(&source).unwrap());
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 3);
    }
}

#[test]
fn checkpoint_depends_on_original_only_when_it_needs_unchanged_bytes() {
    for (boundary, recoverable) in [("after-checkpoint", false), ("checkpoint-whole", true)] {
        let directory = tempfile::tempdir().unwrap();
        interrupt(directory.path(), boundary);
        let source = directory.path().join("source.bin");
        fs::rename(&source, directory.path().join("displaced.bin")).unwrap();
        fs::write(&source, b"external").unwrap();
        let recovery = Recovery::open(&source).unwrap();
        let state = if recoverable {
            RecoveryState::CheckpointReady
        } else {
            RecoveryState::CheckpointSourceChanged
        };
        assert_eq!(recovery.state().unwrap(), state);
        let output = directory.path().join("verified.bin");
        if recoverable {
            assert_eq!(recovery.copy(&output).unwrap(), state);
            assert_eq!(fs::read(&output).unwrap(), b"REPLACED");
        } else {
            assert!(recovery.copy(&output).is_err());
            assert!(!output.exists());
            assert!(recovery_pending(&source).unwrap());
        }
        assert_eq!(recovery.clear().unwrap(), state);
        assert_eq!(fs::read(&source).unwrap(), b"external");
        assert_eq!(
            fs::read(directory.path().join("displaced.bin")).unwrap(),
            SOURCE
        );
    }
}

/// Generated save scratch names in `directory`, sorted by kind.
fn scratch(directory: &Path) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut stages, mut checkpoints, mut records) = (vec![], vec![], vec![]);
    for entry in fs::read_dir(directory).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        if name.starts_with(STAGE_PREFIX) {
            stages.push(name);
        } else if name.starts_with(CHECKPOINT_PREFIX) {
            checkpoints.push(name);
        } else if name.starts_with(".hiewbie-recovery-") {
            records.push(name);
        }
    }
    (stages, checkpoints, records)
}

#[test]
fn a_stop_before_the_early_record_is_published_leaves_no_record_and_an_exact_retry() {
    for boundary in ["before-checkpoint-sync", "before-checkpoint-publish"] {
        let directory = tempfile::tempdir().unwrap();
        interrupt(directory.path(), boundary);
        let source = directory.path().join("source.bin");
        assert_eq!(fs::read(&source).unwrap(), SOURCE, "{boundary}");
        assert!(!recovery_pending(&source).unwrap(), "{boundary}");
        let (stages, checkpoints, records) = scratch(directory.path());
        assert_eq!((stages.len(), checkpoints.len()), (1, 1), "{boundary}");
        assert!(records.is_empty(), "{boundary}: {records:?}");

        // The edits existed only in the stopped session. A new session can
        // apply the same insertion once and publish it normally.
        let mut document = Document::new(FileSource::open(&source).unwrap());
        document.insert_fill(FileOffset::new(2), 2, b'!').unwrap();
        save_document(&mut document).unwrap();
        assert_eq!(fs::read(&source).unwrap(), STAGED, "{boundary}");
        assert!(!recovery_pending(&source).unwrap(), "{boundary}");
        let (_, _, records) = scratch(directory.path());
        assert!(records.is_empty(), "{boundary}: {records:?}");
    }
}

#[test]
fn a_delta_record_refuses_an_in_place_source_write_with_restored_mtime() {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), "after-checkpoint");
    let source = directory.path().join("source.bin");
    let modified = fs::metadata(&source).unwrap().modified().unwrap();
    #[cfg(windows)]
    thread::sleep(Duration::from_millis(25));
    let mut writer = File::options().write(true).open(&source).unwrap();
    writer.write_all(b"ORIGINAL").unwrap();
    writer.set_modified(modified).unwrap();
    drop(writer);

    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(
        recovery.state().unwrap(),
        RecoveryState::CheckpointSourceChanged
    );
    let output = directory.path().join("verified.bin");
    assert!(recovery.copy(&output).is_err());
    assert!(!output.exists());
    assert!(recovery_pending(&source).unwrap());
    assert_eq!(
        recovery.clear().unwrap(),
        RecoveryState::CheckpointSourceChanged
    );
    assert_eq!(fs::read(&source).unwrap(), b"ORIGINAL");
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), modified);
}

#[test]
fn a_complete_stage_recovers_when_the_original_path_is_unusable() {
    for unusable in ["missing", "directory"] {
        let directory = tempfile::tempdir().unwrap();
        interrupt(directory.path(), "before-replace");
        let source = directory.path().join("source.bin");
        let displaced = directory.path().join("displaced.bin");
        fs::rename(&source, &displaced).unwrap();
        if unusable == "directory" {
            fs::create_dir(&source).unwrap();
        }

        assert!(recovery_pending(&source).unwrap(), "{unusable}");
        let recovery = Recovery::open(&source).unwrap();
        assert_eq!(
            recovery.state().unwrap(),
            RecoveryState::SourceChanged,
            "{unusable}"
        );
        let output = directory.path().join("verified.bin");
        assert_eq!(
            recovery.copy(&output).unwrap(),
            RecoveryState::SourceChanged,
            "{unusable}"
        );
        assert_eq!(fs::read(&output).unwrap(), STAGED, "{unusable}");
        assert_eq!(
            recovery.clear().unwrap(),
            RecoveryState::SourceChanged,
            "{unusable}"
        );
        assert!(!recovery_pending(&source).unwrap(), "{unusable}");
        assert_eq!(fs::read(&displaced).unwrap(), SOURCE, "{unusable}");
        assert_eq!(source.is_dir(), unusable == "directory");
        let (stages, checkpoints, records) = scratch(directory.path());
        assert!(stages.is_empty() && checkpoints.is_empty() && records.is_empty());
    }
}

#[test]
fn corrupt_or_truncated_checkpoint_cannot_publish_or_clear_a_stage() {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), "after-checkpoint");
    let source = directory.path().join("source.bin");
    let journal = journal_path(&source).unwrap();
    let mut data = fs::read(&journal).unwrap();
    let payload_start = 12 + u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    data[payload_start] ^= 1;
    fs::write(&journal, &data).unwrap();
    let recovery = Recovery::open(&source).unwrap();
    assert!(recovery.state().is_err());
    let output = directory.path().join("invalid.bin");
    assert!(recovery.copy(&output).is_err());
    assert!(recovery.clear().is_err());
    assert!(!output.exists());
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 4);

    data.pop();
    fs::write(&journal, &data).unwrap();
    assert!(Recovery::open(&source).is_err());
    assert!(recovery_pending(&source).unwrap());
}

#[test]
fn interrupted_replacement_reconciles_both_sides_of_the_commit_point() {
    for (boundary, committed) in [
        ("before-metadata", false),
        ("before-metadata-sync", false),
        ("before-replace", false),
        ("before-reopen", true),
    ] {
        let directory = tempfile::tempdir().unwrap();
        interrupt(directory.path(), boundary);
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
            recovery.completed().record.ranges.as_deref(),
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
    interrupt(directory.path(), "before-metadata");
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
    interrupt(directory.path(), "before-metadata");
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
    interrupt(directory.path(), "before-metadata");
    let source = directory.path().join("source.bin");
    let output = directory.path().join("output");
    let recovery = Recovery::open(&source).unwrap();
    let journal = recovery.completed().journal.clone();
    let stage = journal.with_file_name(&recovery.completed().record.staged_name);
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
    interrupt(directory.path(), "before-reopen");
    let source = directory.path().join("source.bin");
    let journal = journal_path(&source).unwrap();
    fs::write(&journal, b"{\"version\":1").unwrap();

    let error = Recovery::open(&source).err().unwrap();
    assert!(!error.to_string().contains("before replacement"));
    assert_eq!(fs::read(source).unwrap(), STAGED);
    assert!(journal.exists());
}
