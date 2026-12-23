//! `hiewbie --identify` without a terminal.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

#[path = "../../../tests/fixtures/dos_images.rs"]
mod dos;

fn identify(folder: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .arg("--identify")
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace("\r\n", "\n")
}

fn folder() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let mut packed = dos::mz();
    packed[0x1c..0x20].copy_from_slice(b"LZ91");
    fs::write(folder.path().join("game.exe"), packed).unwrap();
    fs::write(folder.path().join("read me.txt"), "hello\n").unwrap();
    fs::write(folder.path().join("empty"), "").unwrap();
    fs::create_dir(folder.path().join("docs")).unwrap();
    folder
}

#[test]
fn every_file_gets_one_line() {
    let folder = folder();
    let output = identify(folder.path(), &["game.exe", "read me.txt", "empty", "docs"]);
    assert!(output.status.success());
    assert_eq!(text(&output.stderr), "");
    assert_eq!(
        text(&output.stdout),
        "game.exe: MS-DOS executable, MZ for MS-DOS, LZEXE v0.91 compressed\n\
         read me.txt: ASCII text\n\
         empty: empty\n\
         docs: directory\n"
    );
}

#[test]
fn a_missing_file_does_not_stop_the_others() {
    let folder = folder();
    let output = identify(folder.path(), &["missing", "read me.txt"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr),
        "hiewbie: 1 file could not be identified\n"
    );
    let printed = text(&output.stdout);
    let lines: Vec<&str> = printed.lines().collect();
    assert!(lines[0].starts_with("missing: cannot open ("), "{printed}");
    assert_eq!(lines[1..], ["read me.txt: ASCII text"]);
}

#[test]
fn json_has_a_schema_version() {
    let folder = folder();
    let output = identify(
        folder.path(),
        &["--json", "game.exe", "docs", "missing", "missing"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr),
        "hiewbie: 2 files could not be identified\n"
    );
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    let files = report["files"].as_array().unwrap();
    assert_eq!(
        files[0],
        serde_json::json!({
            "path": "game.exe",
            "size": dos::mz().len(),
            "type": "MS-DOS executable, MZ for MS-DOS, LZEXE v0.91 compressed",
        })
    );
    assert_eq!(
        files[1],
        serde_json::json!({ "path": "docs", "type": "directory" })
    );
    assert_eq!(files[2]["path"], "missing");
    assert!(files[2]["error"].is_string());
    assert_eq!(files.len(), 4);
}

#[test]
fn files_are_only_read() {
    let folder = folder();
    let path = folder.path().join("game.exe");
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    let before = fs::metadata(&path).unwrap().modified().unwrap();
    assert!(identify(folder.path(), &["game.exe"]).status.success());
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    let mut names: Vec<_> = fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["docs", "empty", "game.exe", "read me.txt"]);
}

#[test]
fn wrong_arguments_are_refused() {
    let folder = folder();
    for (arguments, message) in [
        (&[][..], "--identify requires at least one file"),
        (&["--json"], "--identify requires at least one file"),
        (
            &["empty", "--dump"],
            "--identify accepts only --json and files, not --dump",
        ),
        (&[""], "--identify requires file names that are not empty"),
    ] {
        let output = identify(folder.path(), arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert_eq!(text(&output.stderr), format!("hiewbie: {message}\n"));
    }
    // After `--` everything is a file.
    fs::write(folder.path().join("--json"), "x\n").unwrap();
    let output = identify(folder.path(), &["--", "--json"]);
    assert_eq!(text(&output.stdout), "--json: ASCII text\n");
}
