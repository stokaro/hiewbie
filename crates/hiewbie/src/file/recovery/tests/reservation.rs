//! What a stop inside the fallback publication leaves, and what restore and
//! Clear do with it. The saving process is killed at the boundary, so the
//! files are those of an actual interrupted save.

use super::*;

/// The marker that the stopped child wrote when it reached the boundary.
const MARKER: &str = "ready";
const RECORD: &str = ".hiewbie-recovery-*";
const RESERVATION: &str = ".hiewbie-reserve-*";
const RESERVED: &str = ".hiewbie-reserve-*/original";
const RESERVED_LINK: &str = ".hiewbie-reserve-*/ready";
const STAGE: &str = ".hiewbie-save-*";

/// Every entry in `directory`, sorted. Generated names keep only their prefix,
/// and a reservation also lists its own entries.
fn entries(directory: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        let generic = [
            STAGE_PREFIX,
            CHECKPOINT_PREFIX,
            ".hiewbie-recovery-",
            RESERVE_PREFIX,
        ]
        .into_iter()
        .find(|prefix| name.starts_with(prefix))
        .map_or_else(|| name.clone(), |prefix| format!("{prefix}*"));
        if name.starts_with(RESERVE_PREFIX) {
            for inner in fs::read_dir(entry.path()).unwrap() {
                let inner = inner.unwrap().file_name();
                names.push(format!("{generic}/{}", inner.to_string_lossy()));
            }
        }
        names.push(generic);
    }
    names.sort();
    names
}

#[track_caller]
fn assert_entries(directory: &Path, expected: &[&str]) {
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(entries(directory), expected);
}

fn generated(directory: &Path, prefix: &str) -> PathBuf {
    let mut found = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(prefix)
        });
    let path = found.next().unwrap_or_else(|| panic!("no {prefix}* entry"));
    assert!(found.next().is_none(), "more than one {prefix}* entry");
    path
}

fn same_file(first: &Path, second: &Path) -> bool {
    Handle::from_path(first).unwrap() == Handle::from_path(second).unwrap()
}

/// Stop a fallback save before it links the stage into the vacant path.
fn interrupted_before_link() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), "before-link");
    let source = directory.path().join("source.bin");
    let reservation = generated(directory.path(), RESERVE_PREFIX);
    assert!(!source.try_exists().unwrap());
    assert_entries(
        directory.path(),
        &[MARKER, RECORD, RESERVATION, RESERVED, RESERVED_LINK, STAGE],
    );
    assert_eq!(fs::read(reservation.join("original")).unwrap(), SOURCE);
    assert_eq!(fs::read(reservation.join("ready")).unwrap(), STAGED);
    assert!(same_file(
        &reservation.join("ready"),
        &generated(directory.path(), STAGE_PREFIX)
    ));
    (directory, source, reservation)
}

#[test]
fn a_stop_before_the_link_offers_the_original_back_before_clear() {
    let (directory, source, reservation) = interrupted_before_link();
    let root = directory.path();
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    assert_eq!(
        recovery.reserved_original().unwrap(),
        Some(ReservedOriginal {
            path: fs::canonicalize(&reservation).unwrap().join("original"),
            place: OriginalPlace::Reserved,
        })
    );
    let output = root.join("verified.bin");
    assert_eq!(
        recovery.copy(&output).unwrap(),
        RecoveryState::SourceChanged
    );
    assert_eq!(fs::read(&output).unwrap(), STAGED);

    // Clear would leave the original only in a reservation that nothing
    // verifies any more, so it asks for the original to be moved back first.
    let error = recovery.clear().unwrap_err().to_string();
    assert!(error.contains("--restore-original"), "{error}");
    assert!(recovery_pending(&source).unwrap());
    assert_entries(
        root,
        &[
            MARKER,
            RECORD,
            RESERVATION,
            RESERVED,
            RESERVED_LINK,
            STAGE,
            "verified.bin",
        ],
    );

    let recovery = Recovery::open(&source).unwrap();
    recovery.restore_original().unwrap();
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_entries(root, &[MARKER, RECORD, STAGE, "source.bin", "verified.bin"]);
    assert_eq!(recovery.reserved_original().unwrap(), None);
    // The record still verifies the edit. Moving the original changed its
    // change time, so the source no longer proves the prepared revision.
    assert_ne!(recovery.state().unwrap(), RecoveryState::Committed);
    assert!(recovery.restore_original().is_err());
    assert_ne!(recovery.clear().unwrap(), RecoveryState::Committed);
    assert!(!recovery_pending(&source).unwrap());
    assert_entries(root, &[MARKER, "source.bin", "verified.bin"]);
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_eq!(fs::read(&output).unwrap(), STAGED);
}

#[test]
fn restore_never_replaces_a_file_that_took_the_empty_path() {
    let (directory, source, reservation) = interrupted_before_link();
    let root = directory.path();
    fs::write(&source, b"newcomer").unwrap();
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(
        recovery
            .reserved_original()
            .unwrap()
            .map(|original| original.place),
        Some(OriginalPlace::ReservedPathInUse)
    );
    let Err(SaveError::Io(error)) = recovery.restore_original() else {
        panic!("restore replaced the newcomer");
    };
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&source).unwrap(), b"newcomer");
    let before = [
        MARKER,
        RECORD,
        RESERVATION,
        RESERVED,
        RESERVED_LINK,
        STAGE,
        "source.bin",
    ];
    assert_entries(root, &before);

    // Clear removes the record, the stage and its second link. The original
    // stays in the reservation because the newcomer holds its path.
    assert_eq!(recovery.clear().unwrap(), RecoveryState::SourceChanged);
    assert_entries(root, &[MARKER, RESERVATION, RESERVED, "source.bin"]);
    assert_eq!(fs::read(&source).unwrap(), b"newcomer");
    assert_eq!(fs::read(reservation.join("original")).unwrap(), SOURCE);
}

#[test]
fn a_reservation_that_changed_refuses_restore_and_clear() {
    type Change = fn(&Path, &Path);
    let changes: [(&str, Change); 4] = [
        ("a write to the original", |reservation, _| {
            let mut writer = File::options()
                .append(true)
                .open(reservation.join("original"))
                .unwrap();
            writer.write_all(b"+").unwrap();
        }),
        ("another file as the original", |reservation, _| {
            let original = reservation.join("original");
            fs::remove_file(&original).unwrap();
            fs::write(original, SOURCE).unwrap();
        }),
        ("another file as the stage link", |reservation, _| {
            let ready = reservation.join("ready");
            fs::remove_file(&ready).unwrap();
            fs::write(ready, STAGED).unwrap();
        }),
        ("a file the save did not create", |reservation, _| {
            fs::write(reservation.join("note"), b"keep").unwrap();
        }),
    ];
    for (change, apply) in changes {
        let (directory, source, reservation) = interrupted_before_link();
        apply(&reservation, directory.path());
        let before = entries(directory.path());
        let recovery = Recovery::open(&source).unwrap();
        assert_eq!(
            recovery.state().unwrap(),
            RecoveryState::SourceChanged,
            "{change}"
        );
        assert!(recovery.reserved_original().is_err(), "{change}");
        assert!(recovery.restore_original().is_err(), "{change}");
        assert!(recovery.clear().is_err(), "{change}");
        assert!(!source.try_exists().unwrap(), "{change}");
        assert!(recovery_pending(&source).unwrap(), "{change}");
        assert_eq!(entries(directory.path()), before, "{change}");
        let original = fs::read(reservation.join("original")).unwrap();
        assert!(original.starts_with(SOURCE), "{change}");
    }
}

#[test]
fn a_second_restore_finishes_one_that_stopped_after_the_link() {
    let (directory, source, reservation) = interrupted_before_link();
    // The first restore linked the original back and stopped there.
    fs::hard_link(reservation.join("original"), &source).unwrap();
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(
        recovery
            .reserved_original()
            .unwrap()
            .map(|original| original.place),
        Some(OriginalPlace::Restored)
    );
    recovery.restore_original().unwrap();
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_entries(directory.path(), &[MARKER, RECORD, STAGE, "source.bin"]);
}

/// Stop a fallback save after it linked the stage into the path and before
/// it removed its private names.
fn interrupted_after_link() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), "after-link");
    let source = directory.path().join("source.bin");
    let reservation = generated(directory.path(), RESERVE_PREFIX);
    let stage = generated(directory.path(), STAGE_PREFIX);
    assert_entries(
        directory.path(),
        &[
            MARKER,
            RECORD,
            RESERVATION,
            RESERVED,
            RESERVED_LINK,
            STAGE,
            "source.bin",
        ],
    );
    assert_eq!(fs::read(&source).unwrap(), STAGED);
    assert!(same_file(&source, &stage));
    assert!(same_file(&source, &reservation.join("ready")));
    assert_eq!(fs::read(reservation.join("original")).unwrap(), SOURCE);
    (directory, source, reservation, stage)
}

#[test]
fn clear_after_the_link_removes_what_the_save_left() {
    let (directory, source, reservation, _) = interrupted_after_link();
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::Committed);
    assert_eq!(
        recovery.reserved_original().unwrap(),
        Some(ReservedOriginal {
            path: fs::canonicalize(&reservation).unwrap().join("original"),
            place: OriginalPlace::ReservedPathInUse,
        })
    );
    // The saved file is published, so there is nothing to move back.
    assert!(recovery.restore_original().is_err());
    let output = directory.path().join("verified.bin");
    assert_eq!(recovery.copy(&output).unwrap(), RecoveryState::Committed);
    assert_eq!(recovery.clear().unwrap(), RecoveryState::Committed);
    assert!(!recovery_pending(&source).unwrap());
    assert_entries(directory.path(), &[MARKER, "source.bin", "verified.bin"]);
    assert_eq!(fs::read(&source).unwrap(), STAGED);
    assert_eq!(fs::read(&output).unwrap(), STAGED);
}

#[test]
fn clear_after_the_link_refuses_names_that_are_not_the_save() {
    type Change = fn(&Path, &Path);
    let changes: [(&str, Change); 3] = [
        ("another file as the stage name", |_, stage| {
            fs::remove_file(stage).unwrap();
            fs::write(stage, STAGED).unwrap();
        }),
        ("a write to the reserved original", |reservation, _| {
            let mut writer = File::options()
                .append(true)
                .open(reservation.join("original"))
                .unwrap();
            writer.write_all(b"+").unwrap();
        }),
        ("another file as the stage link", |reservation, _| {
            let ready = reservation.join("ready");
            fs::remove_file(&ready).unwrap();
            fs::write(ready, STAGED).unwrap();
        }),
    ];
    for (change, apply) in changes {
        let (directory, source, reservation, stage) = interrupted_after_link();
        apply(&reservation, &stage);
        let before = entries(directory.path());
        let recovery = Recovery::open(&source).unwrap();
        assert_eq!(
            recovery.state().unwrap(),
            RecoveryState::Committed,
            "{change}"
        );
        let error = recovery.clear().unwrap_err().to_string();
        assert!(error.contains("Inspect it"), "{change}: {error}");
        assert!(recovery_pending(&source).unwrap(), "{change}");
        assert_eq!(entries(directory.path()), before, "{change}");
        assert_eq!(fs::read(&source).unwrap(), STAGED, "{change}");
        assert_eq!(fs::read(&stage).unwrap(), STAGED, "{change}");
        let original = fs::read(reservation.join("original")).unwrap();
        assert!(original.starts_with(SOURCE), "{change}");
    }
}

/// Without a reservation the stage name is not the fallback's link. An
/// exchange stopped before its cleanup leaves the previous file there, and
/// Clear keeps it for inspection as it did before the fallback cleanup.
#[test]
fn clear_without_a_reservation_keeps_another_file_under_the_stage_name() {
    let (directory, source, reservation, stage) = interrupted_after_link();
    fs::remove_file(reservation.join("ready")).unwrap();
    fs::remove_file(reservation.join("original")).unwrap();
    fs::remove_dir(&reservation).unwrap();
    fs::remove_file(&stage).unwrap();
    fs::write(&stage, SOURCE).unwrap();
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.reserved_original().unwrap(), None);
    assert_eq!(recovery.clear().unwrap(), RecoveryState::Committed);
    assert!(!recovery_pending(&source).unwrap());
    assert_entries(directory.path(), &[MARKER, STAGE, "source.bin"]);
    assert_eq!(fs::read(&source).unwrap(), STAGED);
    assert_eq!(fs::read(&stage).unwrap(), SOURCE);
}
