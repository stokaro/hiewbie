//! A restart can give the volume of a record another device number. These
//! tests write the number that the record holds as another one, which is
//! what a renumbered disk looks like to the record's reader.

use super::*;

const RECORDED: u64 = 7;
const CURRENT: u64 = 9;
const OTHER: u64 = 11;

fn id(volume: u64, index: u64) -> FileId {
    FileId { volume, index }
}

fn volume() -> Volume {
    Volume {
        recorded: RECORDED,
        current: CURRENT,
    }
}

#[test]
fn only_identities_on_the_record_volume_move_to_its_current_number() {
    let same = Volume {
        recorded: RECORDED,
        current: RECORDED,
    };
    assert!(!same.renumbered());
    assert_eq!(same.file(id(RECORDED, 5)), id(RECORDED, 5));
    assert_eq!(same.file(id(OTHER, 5)), id(OTHER, 5));

    let moved = volume();
    assert!(moved.renumbered());
    assert_eq!(moved.file(id(RECORDED, 5)), id(CURRENT, 5));
    // A file recorded on another volume keeps its number, so a file on the
    // record's current volume with the same index is not taken for it.
    assert_eq!(moved.file(id(OTHER, 5)), id(OTHER, 5));
    assert_ne!(moved.file(id(OTHER, 5)), id(CURRENT, 5));
    // The old number now means nothing for this record.
    assert_ne!(moved.file(id(RECORDED, 5)), id(RECORDED, 5));
}

/// On Unix the fingerprint holds the device beside the identity, and both
/// move together. On Windows the fingerprint holds no volume.
#[test]
fn a_moved_revision_matches_its_file_on_the_current_volume() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("source.bin");
    fs::write(&path, SOURCE).unwrap();
    let source = FileSource::open(&path).unwrap();
    let mut revision = Revision::capture(&source).unwrap();
    let actual = revision.id;
    let index = actual.index;
    let renumbered = actual.volume ^ 1;
    revision.id = id(renumbered, index);
    #[cfg(unix)]
    {
        revision.fingerprint.unix.0 = renumbered;
    }
    assert!(!revision.matches(&source).unwrap());

    Volume {
        recorded: renumbered,
        current: actual.volume,
    }
    .revision(&mut revision);
    assert_eq!(revision.id, actual);
    assert!(revision.matches(&source).unwrap());

    // A revision recorded on a third volume does not move.
    let mut elsewhere = Revision::capture(&source).unwrap();
    let third = actual.volume ^ 2;
    elsewhere.id = id(third, index);
    #[cfg(unix)]
    {
        elsewhere.fingerprint.unix.0 = third;
    }
    Volume {
        recorded: renumbered,
        current: actual.volume,
    }
    .revision(&mut elsewhere);
    assert_eq!(elsewhere.id, id(third, index));
    assert!(!elsewhere.matches(&source).unwrap());
}

#[test]
fn a_mismatch_names_both_volumes_only_after_a_renumbering() {
    let same = Volume {
        recorded: RECORDED,
        current: RECORDED,
    }
    .mismatch("the stage")
    .to_string();
    assert_eq!(same, "the stage has a different file identity");
    let moved = volume().mismatch("the stage").to_string();
    assert!(moved.contains("written on volume 7"), "{moved}");
    assert!(moved.contains("now on volume 9"), "{moved}");
}

/// The volume number that the record in `directory` holds for its stage.
fn recorded_volume(journal: &Path) -> u64 {
    let bytes = fs::read(journal).unwrap();
    let value = if bytes.starts_with(&checkpoint::MAGIC) {
        let (header, _) = checkpoint_parts(&bytes);
        header["stage_id"]["volume"].as_u64()
    } else {
        let record: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        record["staged_id"]["volume"].as_u64()
    };
    value.unwrap()
}

/// Split a checkpoint into its header and its payload without the digest.
fn checkpoint_parts(bytes: &[u8]) -> (serde_json::Value, &[u8]) {
    let start = checkpoint::MAGIC.len() + 4;
    let length = u32::from_le_bytes(bytes[checkpoint::MAGIC.len()..start].try_into().unwrap());
    let end = start + length as usize;
    let header = serde_json::from_slice(&bytes[start..end]).unwrap();
    (header, &bytes[end..bytes.len() - 32])
}

/// Replace `from` with `to` in a volume identity and, on Unix, in a
/// fingerprint's device.
fn renumber_revision(revision: &mut serde_json::Value, from: u64, to: u64) {
    if revision["id"]["volume"].as_u64() == Some(from) {
        revision["id"]["volume"] = to.into();
    }
    if let Some(device) = revision["fingerprint"]
        .get_mut("unix")
        .and_then(|unix| unix.get_mut(0))
        && device.as_u64() == Some(from)
    {
        *device = to.into();
    }
}

/// Rewrite the record in place, as a restart that renumbered its volume
/// would present it. The record keeps its own file identity.
fn renumber(journal: &Path, from: u64, to: u64) {
    let bytes = fs::read(journal).unwrap();
    let rewritten = if bytes.starts_with(&checkpoint::MAGIC) {
        let (mut header, payload) = checkpoint_parts(&bytes);
        assert_eq!(header["stage_id"]["volume"].as_u64(), Some(from));
        header["stage_id"]["volume"] = to.into();
        renumber_revision(&mut header["source"], from, to);
        let encoded = serde_json::to_vec(&header).unwrap();
        let mut rewritten = checkpoint::MAGIC.to_vec();
        rewritten.extend_from_slice(&u32::try_from(encoded.len()).unwrap().to_le_bytes());
        rewritten.extend_from_slice(&encoded);
        rewritten.extend_from_slice(payload);
        let digest = Sha256::digest(&rewritten);
        rewritten.extend_from_slice(&digest);
        rewritten
    } else {
        let mut record: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(record["staged_id"]["volume"].as_u64(), Some(from));
        record["staged_id"]["volume"] = to.into();
        renumber_revision(&mut record["source"], from, to);
        serde_json::to_vec(&record).unwrap()
    };
    let before = Handle::from_path(journal).unwrap();
    let mut file = File::options()
        .write(true)
        .truncate(true)
        .open(journal)
        .unwrap();
    file.write_all(&rewritten).unwrap();
    file.sync_all().unwrap();
    drop(file);
    assert_eq!(Handle::from_path(journal).unwrap(), before);
}

/// After recovery and Clear, F9 saves the file again with no record left.
#[track_caller]
fn assert_next_save(source: &Path) {
    assert!(!recovery_pending(source).unwrap());
    let before = fs::read(source).unwrap();
    let mut document = Document::new(FileSource::open(source).unwrap());
    document.overwrite(FileOffset::new(0), b"#").unwrap();
    save_document(&mut document).unwrap();
    let mut expected = before;
    expected[0] = b'#';
    assert_eq!(fs::read(source).unwrap(), expected);
    assert!(!recovery_pending(source).unwrap());
}

fn renumbered_case(boundary: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), boundary);
    let source = directory.path().join("source.bin");
    let journal = journal_path(&source).unwrap();
    let current = recorded_volume(&journal);
    renumber(&journal, current, current ^ 0x5a);
    (directory, source, journal)
}

#[test]
fn a_renumbered_volume_keeps_each_record_state_and_clears_for_the_next_save() {
    for (boundary, state, at_source) in [
        ("after-checkpoint", RecoveryState::CheckpointReady, SOURCE),
        ("before-replace", RecoveryState::Prepared, SOURCE),
        ("before-reopen", RecoveryState::Committed, STAGED),
    ] {
        let (directory, source, journal) = renumbered_case(boundary);
        let current = Volume::of(
            &File::open(&journal).unwrap(),
            id(recorded_volume(&journal), 0),
        )
        .unwrap();
        assert!(current.renumbered(), "{boundary}");

        let recovery = Recovery::open(&source).unwrap();
        assert_eq!(recovery.state().unwrap(), state, "{boundary}");
        let output = directory.path().join("verified.bin");
        assert_eq!(recovery.copy(&output).unwrap(), state, "{boundary}");
        assert_eq!(fs::read(&output).unwrap(), STAGED, "{boundary}");
        assert_eq!(recovery.clear().unwrap(), state, "{boundary}");
        assert_eq!(fs::read(&source).unwrap(), at_source, "{boundary}");
        let (stages, checkpoints, records) = scratch(directory.path());
        assert!(
            stages.is_empty() && checkpoints.is_empty() && records.is_empty(),
            "{boundary}: {stages:?} {checkpoints:?} {records:?}"
        );
        assert_next_save(&source);
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "freebsd",
    windows
))]
#[test]
fn a_renumbered_volume_still_finds_the_reservation_of_a_fallback_save() {
    // Before the link the original is only in the reservation.
    let (directory, source, _) = renumbered_case("before-link");
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    let reserved = recovery.reserved_original().unwrap().unwrap();
    assert_eq!(reserved.place, OriginalPlace::Reserved);
    recovery.restore_original().unwrap();
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_eq!(recovery.clear().unwrap(), RecoveryState::SourceChanged);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    assert_next_save(&source);

    // After the link Clear removes the stage name and the reservation.
    let (directory, source, _) = renumbered_case("after-link");
    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::Committed);
    assert_eq!(
        recovery.reserved_original().unwrap().unwrap().place,
        OriginalPlace::ReservedPathInUse
    );
    assert_eq!(recovery.clear().unwrap(), RecoveryState::Committed);
    assert_eq!(fs::read(&source).unwrap(), STAGED);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    assert_next_save(&source);
}

/// After a renumbering only the index on the record's current volume is
/// compared. Another file there with the stage's name is still refused, and
/// the message names both volumes.
#[test]
fn a_renumbered_record_refuses_another_file_under_the_stage_name() {
    let (directory, source, journal) = renumbered_case("before-replace");
    let stage = fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(STAGE_PREFIX)
        })
        .unwrap();
    // Create the other file while the stage exists, so that a filesystem
    // that reuses inode numbers cannot give it the stage's number.
    let other = directory.path().join("other.bin");
    fs::write(&other, STAGED).unwrap();
    fs::rename(&other, &stage).unwrap();
    // Windows refuses to read the record while recovery holds its lock.
    let recorded = recorded_volume(&journal);
    let recovery = Recovery::open(&source).unwrap();
    let error = recovery.state().unwrap_err().to_string();
    assert!(error.contains("different file identity"), "{error}");
    assert!(
        error.contains(&format!("written on volume {recorded}")),
        "{error}"
    );
    assert!(recovery.clear().is_err());
    assert!(recovery_pending(&source).unwrap());
    assert_eq!(fs::read(&stage).unwrap(), STAGED);
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
}

/// A source recorded on another volume than its record cannot be followed
/// to a new number. Its revision is then unknown, so recovery reports an
/// uncertain source and still copies the verified stage.
#[test]
fn a_source_recorded_on_another_volume_stays_uncertain_after_a_renumbering() {
    let directory = tempfile::tempdir().unwrap();
    interrupt(directory.path(), "before-replace");
    let source = directory.path().join("source.bin");
    let journal = journal_path(&source).unwrap();
    let current = recorded_volume(&journal);
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    renumber_revision(&mut record["source"], current, current ^ 0x33);
    record["staged_id"]["volume"] = (current ^ 0x5a).into();
    fs::write(&journal, serde_json::to_vec(&record).unwrap()).unwrap();

    let recovery = Recovery::open(&source).unwrap();
    assert_eq!(recovery.state().unwrap(), RecoveryState::SourceChanged);
    let output = directory.path().join("verified.bin");
    assert_eq!(
        recovery.copy(&output).unwrap(),
        RecoveryState::SourceChanged
    );
    assert_eq!(fs::read(&output).unwrap(), STAGED);
    assert_eq!(recovery.clear().unwrap(), RecoveryState::SourceChanged);
    assert_eq!(fs::read(&source).unwrap(), SOURCE);
    assert_next_save(&source);
}
