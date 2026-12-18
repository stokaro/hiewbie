use hiewbie::file::{FileSource, SaveJob, SaveStart};
use hiewbie_core::{Document, FileOffset};
use std::{fs, path::Path, process::Command};

fn run(options: &[&str], cwd: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(options)
        .current_dir(cwd)
        .output()
        .unwrap()
}

#[test]
fn cli_verifies_and_copies_a_recovery_record_after_failed_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    fs::write(&source, b"ABCD").unwrap();
    let mut document = Document::new(FileSource::open(&source).unwrap());
    document.insert_fill(FileOffset::new(1), 3, b'!').unwrap();
    let SaveStart::Staging(mut job) = SaveJob::begin(&document, false).unwrap() else {
        panic!("expected a staged save");
    };
    while !job.is_staged() {
        job.step(&mut document).unwrap();
    }
    fs::write(&source, b"external revision").unwrap();
    assert!(job.commit(&document).is_err());
    drop(document);

    let report = run(&["--recovery", "source.bin"], directory.path());
    assert!(report.status.success(), "{report:?}");
    let stdout = String::from_utf8(report.stdout).unwrap();
    assert!(stdout.contains("Its replacement state is uncertain."));
    assert!(stdout.contains("Verified recovery bytes [0, 7)."));

    let rejected = run(
        &["--recover-copy", "source.bin", "source.bin"],
        directory.path(),
    );
    assert!(!rejected.status.success());
    let copy = run(
        &["--recover-copy", "out.bin", "source.bin"],
        directory.path(),
    );
    assert!(copy.status.success(), "{copy:?}");
    assert_eq!(
        fs::read(directory.path().join("out.bin")).unwrap(),
        b"A!!!BCD"
    );
    assert_eq!(fs::read(&source).unwrap(), b"external revision");

    let cleared = run(&["--clear-recovery", "source.bin"], directory.path());
    assert!(cleared.status.success(), "{cleared:?}");
    assert!(
        !run(&["--recovery", "source.bin"], directory.path())
            .status
            .success()
    );
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

/// Names in `directory`, sorted, with the generated suffixes removed.
#[cfg(unix)]
fn entries(directory: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            [".hiewbie-recovery-", ".hiewbie-reserve-", ".hiewbie-save-"]
                .into_iter()
                .find(|prefix| name.starts_with(prefix))
                .map_or(name.clone(), |prefix| format!("{prefix}*"))
        })
        .collect();
    names.sort();
    names
}

/// The layout that a fallback save stopped before its link leaves: a
/// complete record, the stage, and the original in a reservation beside an
/// empty path. A real stop is exercised by the library's process tests; here
/// the record comes from a save refused after staging, and the reservation
/// is arranged the way the fallback arranges it.
#[cfg(unix)]
fn reserved_before_link(directory: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::MetadataExt;

    let source = directory.join("source.bin");
    fs::write(&source, b"ABCD").unwrap();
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
    // record is written and keeps every other recorded field. Linux stamps
    // the change time from a coarse clock, so a link in the same tick as the
    // write leaves it unchanged; repeat until it moves.
    let link = directory.join("link");
    let mut advanced = false;
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        fs::hard_link(&source, &link).unwrap();
        fs::remove_file(&link).unwrap();
        let now = fs::metadata(&source).unwrap();
        if (now.ctime(), now.ctime_nsec()) != (written.ctime(), written.ctime_nsec()) {
            advanced = true;
            break;
        }
    }
    assert!(
        advanced,
        "the fixture filesystem did not advance the change time"
    );
    assert!(job.commit(&document).is_err());
    drop(document);
    let reservation = directory.join(".hiewbie-reserve-Ab12Cd");
    fs::create_dir(&reservation).unwrap();
    fs::rename(&source, reservation.join("original")).unwrap();
    let stage = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains(".hiewbie-save-"))
        .unwrap();
    fs::hard_link(stage, reservation.join("ready")).unwrap();
    reservation
}

#[cfg(unix)]
#[test]
fn cli_moves_a_reserved_original_back_before_clear() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let reservation = reserved_before_link(root);
    let leftovers = [
        ".hiewbie-recovery-*",
        ".hiewbie-reserve-*",
        ".hiewbie-save-*",
    ];
    assert_eq!(entries(root), leftovers);

    let report = run(&["--recovery", "source.bin"], root);
    assert!(report.status.success(), "{report:?}");
    let stdout = String::from_utf8(report.stdout).unwrap();
    assert!(
        stdout.contains("The source path is empty. The original file is in"),
        "{stdout}"
    );
    assert!(stdout.contains(".hiewbie-reserve-Ab12Cd/original."));
    // Without a terminal nothing is asked and nothing moves.
    assert!(stdout.contains("Use --restore-original to move it back"));
    assert_eq!(entries(root), leftovers);

    let refused = run(&["--clear-recovery", "source.bin"], root);
    assert!(!refused.status.success());
    let stderr = String::from_utf8(refused.stderr).unwrap();
    assert!(stderr.contains("--restore-original"), "{stderr}");
    assert_eq!(entries(root), leftovers);

    // Opening the empty path without a terminal names the reservation.
    let opened = run(&["--dump", "source.bin"], root);
    assert!(!opened.status.success());
    let stderr = String::from_utf8(opened.stderr).unwrap();
    assert!(
        stderr.contains("An interrupted save left the original file in"),
        "{stderr}"
    );

    let restored = run(&["--restore-original", "source.bin"], root);
    assert!(restored.status.success(), "{restored:?}");
    assert!(
        String::from_utf8(restored.stdout)
            .unwrap()
            .contains("The original file is back at")
    );
    assert_eq!(fs::read(root.join("source.bin")).unwrap(), b"ABCD");
    assert!(!reservation.exists());
    assert_eq!(
        entries(root),
        [".hiewbie-recovery-*", ".hiewbie-save-*", "source.bin"]
    );
    assert!(
        !run(&["--restore-original", "source.bin"], root)
            .status
            .success()
    );

    let copy = run(&["--recover-copy", "out.bin", "source.bin"], root);
    assert!(copy.status.success(), "{copy:?}");
    assert_eq!(fs::read(root.join("out.bin")).unwrap(), b"A!!!BCD");
    let cleared = run(&["--clear-recovery", "source.bin"], root);
    assert!(cleared.status.success(), "{cleared:?}");
    assert_eq!(entries(root), ["out.bin", "source.bin"]);
    assert_eq!(fs::read(root.join("source.bin")).unwrap(), b"ABCD");
}

#[cfg(unix)]
#[test]
fn cli_keeps_a_reserved_original_when_another_file_took_its_path() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let reservation = reserved_before_link(root);
    fs::write(root.join("source.bin"), b"newcomer").unwrap();

    let report = run(&["--recovery", "source.bin"], root);
    assert!(report.status.success(), "{report:?}");
    let stdout = String::from_utf8(report.stdout).unwrap();
    assert!(
        stdout.contains("Another file uses the source path, so it stays there."),
        "{stdout}"
    );
    let refused = run(&["--restore-original", "source.bin"], root);
    assert!(!refused.status.success());
    assert_eq!(fs::read(root.join("source.bin")).unwrap(), b"newcomer");

    let cleared = run(&["--clear-recovery", "source.bin"], root);
    assert!(cleared.status.success(), "{cleared:?}");
    assert!(
        String::from_utf8(cleared.stdout)
            .unwrap()
            .contains("The original file stays in")
    );
    assert_eq!(entries(root), [".hiewbie-reserve-*", "source.bin"]);
    assert_eq!(fs::read(reservation.join("original")).unwrap(), b"ABCD");
    assert_eq!(
        fs::read_dir(&reservation).unwrap().count(),
        1,
        "only the original stays in the reservation"
    );
}
