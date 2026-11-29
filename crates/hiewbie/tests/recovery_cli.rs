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
