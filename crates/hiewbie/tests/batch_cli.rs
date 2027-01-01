//! `--batch`: one operation on several files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tempfile::TempDir;

const REPLACE: [&str; 4] = ["--find", "74 ?? 48", "--replace", "EB ?? 90"];

struct Files {
    directory: TempDir,
}

impl Files {
    fn new(files: &[(&str, &[u8])]) -> Self {
        let directory = tempfile::tempdir().unwrap();
        for (name, bytes) in files {
            fs::write(directory.path().join(name), bytes).unwrap();
        }
        fs::create_dir(directory.path().join("out")).unwrap();
        Self { directory }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        fs::read(self.path(name)).unwrap()
    }

    fn names(&self, directory: &str) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.path(directory))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_hiewbie"))
            .current_dir(self.directory.path())
            .arg("--batch")
            .args(arguments)
            .output()
            .unwrap()
    }

    /// Run with `--json`. The report comes also when the run fails.
    fn report(&self, succeeds: bool, arguments: &[&str]) -> Value {
        let output = self.run(&[&["--json"], arguments].concat());
        let printed = text(&output) + &errors(&output);
        assert_eq!(output.status.success(), succeeds, "{printed}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["schema_version"], 1);
        report
    }
}

fn errors(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn text(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn statuses(report: &Value) -> Vec<&str> {
    let files = report["files"].as_array().unwrap();
    files
        .iter()
        .map(|file| file["status"].as_str().unwrap())
        .collect()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn script(path: &Path, commands: &Value) {
    let script = json!({"schema_version": 1, "commands": commands});
    fs::write(path, serde_json::to_vec(&script).unwrap()).unwrap();
}

#[test]
fn a_plan_shows_every_change_and_writes_nothing() {
    let files = Files::new(&[
        ("a.bin", &[0, 0x74, 5, 0x48, 1, 0x74, 9, 0x48]),
        ("b.bin", &[1, 2, 3]),
    ]);
    let output = files.run(&[&REPLACE[..], &["a.bin", "b.bin"]].concat());
    assert!(output.status.success(), "{}", errors(&output));
    assert_eq!(
        text(&output),
        "a.bin: 4 changes\n\
         \x20 00000001  74 -> EB\n\
         \x20 00000003  48 -> 90\n\
         \x20 00000005  74 -> EB\n\
         \x20 00000007  48 -> 90\n\
         b.bin: no match\n\
         2 files: 1 to change, 1 without a match. Nothing was written. \
         Use --output-dir DIR or --in-place to write\n"
    );
    assert_eq!(files.bytes("a.bin"), [0, 0x74, 5, 0x48, 1, 0x74, 9, 0x48]);
    assert_eq!(files.names("."), ["a.bin", "b.bin", "out"]);
}

#[test]
fn the_report_has_the_hashes_and_the_changes() {
    let files = Files::new(&[("a.bin", &[1, 2, 3, 4]), ("b.bin", &[2])]);
    let report = files.report(
        true,
        &[
            "--find",
            "02 03",
            "--replace",
            "AA BB CC",
            "--output-dir",
            "out",
            "a.bin",
            "b.bin",
        ],
    );
    let expected = [1, 0xAA, 0xBB, 0xCC, 4];
    assert_eq!(files.bytes("out/a.bin"), expected);
    assert_eq!(files.bytes("a.bin"), [1, 2, 3, 4]);
    assert_eq!(files.names("out"), ["a.bin"]);
    assert_eq!(
        report,
        json!({
            "schema_version": 1,
            "writes": true,
            "files": [
                {
                    "path": "a.bin",
                    "status": "written",
                    "matches": 1,
                    "input": {"size": 4, "sha256": sha256(&[1, 2, 3, 4])},
                    "output": {"size": 5, "sha256": sha256(&expected)},
                    "output_path": Path::new("out").join("a.bin"),
                    "change_count": 1,
                    "changes": [
                        {"offset": 1, "removed": 2, "inserted": 3, "before": "0203", "after": "aabbcc"}
                    ],
                },
                {
                    "path": "b.bin",
                    "status": "unmatched",
                    "matches": 0,
                    "input": {"size": 1, "sha256": sha256(&[2])},
                    "change_count": 0,
                    "changes": [],
                },
            ],
        })
    );
}

#[test]
fn one_failure_in_the_plan_stops_every_write() {
    let original = [0x74, 1, 0x48];
    let files = Files::new(&[("a.bin", &original), ("c.bin", &original)]);
    let arguments = [
        &REPLACE[..],
        &["--in-place", "a.bin", "missing.bin", "c.bin"],
    ]
    .concat();
    let report = files.report(false, &arguments);
    assert_eq!(statuses(&report), ["not-started", "failed", "not-started"]);
    assert_eq!(files.bytes("a.bin"), original);
    assert_eq!(files.bytes("c.bin"), original);

    let output = files.run(&[&["--keep-going"], &arguments[..]].concat());
    assert!(!output.status.success());
    assert!(
        errors(&output).contains("3 files: 2 written, 1 failed"),
        "{}",
        errors(&output)
    );
    assert_eq!(files.bytes("a.bin"), [0xEB, 1, 0x90]);
    assert_eq!(files.bytes("c.bin"), [0xEB, 1, 0x90]);
}

#[test]
fn a_required_number_of_matches_is_checked_before_the_first_write() {
    let files = Files::new(&[("a.bin", &[9]), ("b.bin", &[9, 9]), ("c.bin", &[1])]);
    let report = files.report(
        false,
        &[
            "--find",
            "09",
            "--replace",
            "08",
            "--matches",
            "1",
            "--in-place",
            "a.bin",
            "b.bin",
            "c.bin",
        ],
    );
    assert_eq!(statuses(&report), ["not-started", "failed", "failed"]);
    assert_eq!(
        report["files"][1]["error"],
        "2 matches, and --matches requires 1"
    );
    assert_eq!(
        report["files"][2]["error"],
        "no match, and --matches requires 1"
    );
    assert_eq!(files.bytes("a.bin"), [9]);
}

#[test]
fn a_file_is_planned_once_under_all_its_names() {
    let files = Files::new(&[("a.bin", &[0x74, 1, 0x48])]);
    fs::hard_link(files.path("a.bin"), files.path("link.bin")).unwrap();
    let report = files.report(
        false,
        &[
            &REPLACE[..],
            &["--output-dir", "out", "a.bin", "./a.bin", "link.bin"],
        ]
        .concat(),
    );
    assert_eq!(statuses(&report), ["not-started", "failed", "failed"]);
    for index in [1, 2] {
        assert_eq!(report["files"][index]["error"], "the same file as a.bin");
    }
    assert!(files.names("out").is_empty());
}

#[test]
fn a_file_with_several_names_keeps_them_or_fails_in_the_plan() {
    let files = Files::new(&[("a.bin", &[0x74, 1, 0x48])]);
    fs::hard_link(files.path("a.bin"), files.path("link.bin")).unwrap();
    let report = files.report(
        false,
        &["--find", "01", "--replace", "02 03", "--in-place", "a.bin"],
    );
    assert_eq!(statuses(&report), ["failed"]);
    let error = report["files"][0]["error"].as_str().unwrap();
    assert!(error.starts_with("the file has several names"), "{error}");
    assert_eq!(files.bytes("link.bin"), [0x74, 1, 0x48]);
}

#[test]
fn an_output_replaces_no_file() {
    let original = [0x74, 1, 0x48];
    let files = Files::new(&[("a.bin", &original), ("b.bin", &original)]);
    fs::create_dir(files.path("other")).unwrap();
    fs::write(files.path("other/a.bin"), [0x74, 2, 0x48]).unwrap();
    fs::write(files.path("out/b.bin"), [7]).unwrap();
    let other = Path::new("other").join("a.bin");
    let report = files.report(
        false,
        &[
            &REPLACE[..],
            &[
                "--keep-going",
                "--output-dir",
                "out",
                "a.bin",
                other.to_str().unwrap(),
                "b.bin",
            ],
        ]
        .concat(),
    );
    assert_eq!(statuses(&report), ["written", "failed", "failed"]);
    let error = |index: usize| report["files"][index]["error"].as_str().unwrap();
    assert!(error(1).starts_with("another file is written to "));
    assert!(error(2).ends_with(" already exists"));
    assert_eq!(files.bytes("out/a.bin"), [0xEB, 1, 0x90]);
    assert_eq!(files.bytes("out/b.bin"), [7]);

    // The directory of the files themselves has all the names already.
    let report = files.report(
        false,
        &[&REPLACE[..], &["--output-dir", ".", "a.bin"]].concat(),
    );
    assert_eq!(statuses(&report), ["failed"]);
    assert_eq!(files.bytes("a.bin"), original);
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_saved_fails_in_the_plan() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let original = [0x74, 1, 0x48];
    let files = Files::new(&[("a.bin", &original), ("b.bin", &original)]);
    symlink("a.bin", files.path("link.bin")).unwrap();
    fs::set_permissions(files.path("b.bin"), fs::Permissions::from_mode(0o444)).unwrap();
    let report = files.report(
        false,
        &[&REPLACE[..], &["--in-place", "link.bin", "b.bin"]].concat(),
    );
    assert_eq!(statuses(&report), ["failed", "failed"]);
    let error = |index: usize| report["files"][index]["error"].as_str().unwrap();
    assert!(error(0).starts_with("a symbolic link is not replaced"));
    assert!(error(1).starts_with("the file is read-only"));

    // Copies need neither.
    let report = files.report(
        true,
        &[&REPLACE[..], &["--output-dir", "out", "link.bin", "b.bin"]].concat(),
    );
    assert_eq!(statuses(&report), ["written", "written"]);
    assert_eq!(files.bytes("out/link.bin"), [0xEB, 1, 0x90]);
    assert_eq!(files.bytes("a.bin"), original);
}

#[test]
fn a_script_gives_the_bytes_of_its_replay_in_every_file() {
    let files = Files::new(&[("a.bin", &[1, 2, 3, 4]), ("b.bin", &[5, 6, 7, 8, 9])]);
    script(
        &files.path("steps.json"),
        &json!([
            {"id": "view.set-mode", "arguments": {"mode": "hex"}},
            {"id": "block.select-file-range", "arguments": {"offset": 1, "length": 2}},
            {"id": "block.fill", "arguments": {"pattern": [0xAB, 0xCD]}},
        ]),
    );
    let report = files.report(
        true,
        &["--script", "steps.json", "--in-place", "a.bin", "b.bin"],
    );
    assert_eq!(statuses(&report), ["written", "written"]);
    assert!(report["files"][0].get("matches").is_none());
    assert_eq!(files.bytes("a.bin"), [1, 0xAB, 0xCD, 4]);
    assert_eq!(files.bytes("b.bin"), [5, 0xAB, 0xCD, 8, 9]);

    let report = files.report(true, &["--script", "steps.json", "a.bin"]);
    assert_eq!(statuses(&report), ["unchanged"]);
}

#[test]
fn a_script_that_fails_in_one_file_names_the_command() {
    let files = Files::new(&[("a.bin", &[1, 2, 3, 4]), ("short.bin", &[1])]);
    script(
        &files.path("steps.json"),
        &json!([
            {"id": "edit.begin"},
            {"id": "navigate.goto", "arguments": {"offset": 3}},
            {"id": "edit.write-byte", "arguments": {"byte": 9}},
        ]),
    );
    let report = files.report(
        false,
        &["--script", "steps.json", "--in-place", "a.bin", "short.bin"],
    );
    assert_eq!(statuses(&report), ["not-started", "failed"]);
    let error = report["files"][1]["error"].as_str().unwrap();
    assert!(error.contains("command 2"), "{error}");
    assert!(error.contains("after the end of the file"), "{error}");
    assert_eq!(files.bytes("a.bin"), [1, 2, 3, 4]);
}

#[test]
fn the_report_limits_the_changes_of_a_file_and_counts_all() {
    let content: Vec<u8> = [1, 0].repeat(300);
    let files = Files::new(&[("a.bin", &content)]);
    let replace = ["--find", "01", "--replace", "02", "a.bin"];
    let report = files.report(true, &replace);
    assert_eq!(report["files"][0]["change_count"], 300);
    assert_eq!(report["files"][0]["changes"].as_array().unwrap().len(), 256);
    let output = files.run(&replace);
    assert!(text(&output).contains("a.bin: 300 changes\n"));
    assert!(text(&output).contains("\n  and 292 more\n"));
}

/// The scan of the second file takes far longer than the signal, because it has 1 TiB.
#[cfg(unix)]
#[test]
fn ctrl_c_ends_the_run_with_a_complete_report() {
    use std::io::{BufRead as _, BufReader, Read as _};
    use std::process::Stdio;

    let files = Files::new(&[("a.bin", &[0x74, 1, 0x48]), ("c.bin", &[0x74, 1, 0x48])]);
    let long = fs::File::create(files.path("b.bin")).unwrap();
    if long.set_len(1 << 40).is_err() {
        // The file system has no files of this size.
        return;
    }
    let mut run = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .current_dir(files.directory.path())
        .arg("--batch")
        .args(REPLACE)
        .args(["a.bin", "b.bin", "c.bin"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(run.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert_eq!(line, "a.bin: 2 changes\n");
    let signal = Command::new("kill")
        .args(["-INT", &run.id().to_string()])
        .status()
        .unwrap();
    assert!(signal.success());
    let mut rest = String::new();
    output.read_to_string(&mut rest).unwrap();
    assert!(
        rest.ends_with("b.bin: canceled\nc.bin: canceled\n"),
        "{rest}"
    );
    let output = run.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        errors(&output).contains("3 files: 1 to change, 2 canceled. Nothing was written"),
        "{}",
        errors(&output)
    );
}

#[test]
fn a_request_without_a_clear_meaning_is_refused() {
    let files = Files::new(&[("a.bin", &[1])]);
    for (arguments, message) in [
        (&["a.bin"][..], "either --find with --replace, or --script"),
        (&["--find", "01", "a.bin"], "either --find with --replace"),
        (
            &["--find", "01", "--replace", "02", "--script", "x", "a.bin"],
            "either --find with --replace, or --script",
        ),
        (&["--find", "01", "--replace", "02"], "at least one file"),
        (
            &["--find", "0", "--replace", "02", "a.bin"],
            "0 has an odd number of digits",
        ),
        (
            &["--find", "01", "--replace", "0xDEAD", "a.bin"],
            "the byte order of 0xDEAD",
        ),
        (&["--find", "0102", "--replace", "??", "a.bin"], "length of"),
        (
            &["--find", "01", "--find", "02", "--replace", "02", "a.bin"],
            "--find can only be used once",
        ),
        (
            &["--find", "01", "--replace", "02", "--matches", "0", "a.bin"],
            "--matches requires a decimal count",
        ),
        (
            &["--script", "x", "--matches", "1", "a.bin"],
            "--matches requires --find and --replace",
        ),
        (
            &[
                "--find",
                "01",
                "--replace",
                "02",
                "--in-place",
                "--output-dir",
                "out",
                "a.bin",
            ],
            "cannot be combined",
        ),
        (
            &[
                "--find",
                "01",
                "--replace",
                "02",
                "--output-dir",
                "no",
                "a.bin",
            ],
            "requires a directory that exists",
        ),
        (&["--read-only", "a.bin"], "does not accept --read-only"),
    ] {
        let output = files.run(arguments);
        assert!(!output.status.success(), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert!(errors(&output).contains(message), "{}", errors(&output));
    }
    assert_eq!(files.bytes("a.bin"), [1]);
}

/// The names stay as they are in the output folder, also when the report cannot show them.
#[test]
fn names_outside_ascii_and_unicode_keep_their_bytes() {
    let change = [0x74, 1, 0x48];
    let files = Files::new(&[("имя 界.bin", &change)]);
    let arguments = [&REPLACE[..], &["--output-dir", "out"]].concat();
    let report = files.report(true, &[&arguments[..], &["имя 界.bin"]].concat());
    assert_eq!(report["files"][0]["path"], "имя 界.bin");
    assert_eq!(files.bytes("out/имя 界.bin"), [0xEB, 1, 0x90]);

    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let name = OsStr::from_bytes(b"odd\xff.bin");
        if fs::write(files.directory.path().join(name), change).is_err() {
            // macOS has no such names.
            return;
        }
        let output = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
            .current_dir(files.directory.path())
            .args(["--batch", "--json"])
            .args(&arguments)
            .arg(name)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", errors(&output));
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["files"][0]["path"], "odd\u{fffd}.bin");
        let written = files.path("out").join(name);
        assert_eq!(fs::read(written).unwrap(), [0xEB, 1, 0x90]);
    }
}

/// The system refuses a file above its limit in the middle of the run.
#[cfg(unix)]
#[test]
fn a_write_that_fails_leaves_a_complete_report_and_no_part_of_a_file() {
    let change = [0x74, 1, 0x48];
    let mut long = vec![0; 4 << 20];
    long[..3].copy_from_slice(&change);
    for (keep_going, expected) in [
        (false, ["written", "failed", "not-started"]),
        (true, ["written", "failed", "written"]),
    ] {
        let files = Files::new(&[("a.bin", &change), ("b.bin", &long), ("c.bin", &change)]);
        // Files of at most 1 MiB or 2 MiB, by the unit of the shell. Without the
        // trap the signal of the limit would end the program.
        let output = Command::new("sh")
            .current_dir(files.directory.path())
            .args(["-c", "trap '' XFSZ; ulimit -f 2048; exec \"$0\" \"$@\""])
            .arg(env!("CARGO_BIN_EXE_hiewbie"))
            .args(["--batch", "--json"])
            .args(REPLACE)
            .args(["--output-dir", "out"])
            .args(keep_going.then_some("--keep-going"))
            .args(["a.bin", "b.bin", "c.bin"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{}", errors(&output));
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(statuses(&report), expected, "{report:#}");
        assert!(report["files"][1]["error"].is_string());
        let written: Vec<&str> = expected
            .iter()
            .zip(["a.bin", "b.bin", "c.bin"])
            .filter_map(|(status, name)| (*status == "written").then_some(name))
            .collect();
        assert_eq!(files.names("out"), written);
        assert_eq!(files.bytes("b.bin"), long);
    }
}

/// Ctrl+C while the second file is written. Its copy has 8 GiB, mostly holes.
#[cfg(unix)]
#[test]
fn ctrl_c_during_a_write_keeps_the_files_before_it_and_removes_its_own_part() {
    use std::io::{BufRead as _, BufReader, Read as _};
    use std::process::Stdio;

    let files = Files::new(&[("a.bin", &[1, 2, 3, 4]), ("c.bin", &[1, 2, 3, 4])]);
    let long = fs::File::create(files.path("b.bin")).unwrap();
    if long.set_len(8 << 30).is_err() {
        return;
    }
    // A script does not read the whole file to plan it.
    script(
        &files.path("steps.json"),
        &json!([
            {"id": "edit.begin"},
            {"id": "edit.write-byte", "arguments": {"byte": 9}},
        ]),
    );
    let mut run = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .current_dir(files.directory.path())
        .args(["--batch", "--script", "steps.json", "--output-dir", "out"])
        .args(["a.bin", "b.bin", "c.bin"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(run.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert!(line.starts_with("a.bin: "), "{line}");
    let signal = Command::new("kill")
        .args(["-INT", &run.id().to_string()])
        .status()
        .unwrap();
    assert!(signal.success());
    let mut rest = String::new();
    output.read_to_string(&mut rest).unwrap();
    let output = run.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{rest}");
    assert!(rest.contains("b.bin: canceled\n"), "{rest}");
    assert!(rest.contains("c.bin: not started\n"), "{rest}");
    assert_eq!(files.names("out"), ["a.bin"]);
    assert_eq!(files.bytes("out/a.bin"), [9, 2, 3, 4]);
    // The report has no progress, because its output is no terminal.
    assert!(!errors(&output).contains("Writing"), "{}", errors(&output));
}

#[test]
fn a_mask_names_the_files_as_a_shell_would() {
    let change = [0x74, 5, 0x48];
    let files = Files::new(&[("b.bin", &change), ("a.bin", &change), ("c.txt", &change)]);
    fs::create_dir(files.path("sub")).unwrap();
    fs::write(files.path("sub/d.bin"), change).unwrap();
    let paths = |arguments: &[&str]| {
        let report = files.report(true, &[&REPLACE[..], arguments].concat());
        let files = report["files"].as_array().unwrap();
        files
            .iter()
            .map(|file| file["path"].as_str().unwrap().replace('\\', "/"))
            .collect::<Vec<_>>()
    };
    assert_eq!(paths(&["*.bin"]), ["a.bin", "b.bin"]);
    // The switch counts for the masks behind it.
    assert_eq!(
        paths(&["?.txt", "--subfolders", "*.bin"]),
        ["c.txt", "a.bin", "b.bin", "sub/d.bin"]
    );
    if cfg!(windows) {
        assert_eq!(paths(&["/s", "D.BIN*"]), ["sub/d.bin"]);
    }
    assert!(
        files
            .run(&[&REPLACE[..], &["--in-place", "b*"]].concat())
            .status
            .success()
    );
    assert_eq!(files.bytes("b.bin"), [0xeb, 5, 0x90]);
    assert_eq!(files.bytes("a.bin"), change);

    let output = files.run(&[&REPLACE[..], &["a.bin", "*.dll"]].concat());
    assert!(!output.status.success() && output.stdout.is_empty());
    assert!(
        errors(&output).contains("no file matches *.dll"),
        "{}",
        errors(&output)
    );
    let output = files.run(&[&REPLACE[..], &["--", "*.bin"]].concat());
    assert!(!output.status.success(), "{}", text(&output));
}
