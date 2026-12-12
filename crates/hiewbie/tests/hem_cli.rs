//! `--run-hem` with the 32-bit helper and the fixture module.
//!
//! The Windows CI job builds `hiewbie-hem-host` and `hiewbie-hem-fixture` for
//! i686-pc-windows-msvc and names them in `HIEWBIE_HEM_HOST` and
//! `HIEWBIE_HEM_FIXTURE`. Without them the tests that run the module return
//! early; the command line checks run everywhere.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn hiewbie() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
}

fn input(directory: &Path) -> (PathBuf, Vec<u8>) {
    let mut bytes: Vec<u8> = (0..=255).collect();
    bytes[0x40..0x46].copy_from_slice(b"needle");
    bytes[0x90..0x96].copy_from_slice(b"NEEDLE");
    let path = directory.join("input.bin");
    std::fs::write(&path, &bytes).unwrap();
    (path, bytes)
}

/// The helper and the module, when this run has them.
fn fixture() -> Option<(String, String)> {
    let host = std::env::var("HIEWBIE_HEM_HOST").ok()?;
    let module = std::env::var("HIEWBIE_HEM_FIXTURE").ok()?;
    Some((host, module))
}

fn run(host: &str, module: &str, arguments: &[&str], file: &Path) -> Output {
    hiewbie()
        .env("HIEWBIE_HEM_HOST", host)
        .args(["--run-hem", module, "--json"])
        .args(arguments)
        .arg(file)
        .output()
        .unwrap()
}

fn report(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn hem_answers_need_the_runner_and_the_runner_names_a_missing_helper() {
    let output = hiewbie()
        .args(["--hem-answer", "1", "x.bin"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--hem-answer requires --run-hem"));

    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let module = directory.path().join("module.hem");
    std::fs::write(&module, b"MZ").unwrap();
    let output = hiewbie()
        .env(
            "HIEWBIE_HEM_HOST",
            directory.path().join("missing-helper.exe"),
        )
        .arg("--run-hem")
        .arg(&module)
        .arg(&file)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot start"));
}

#[test]
fn the_fixture_xors_the_block_and_the_copy_holds_the_reviewed_bytes() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, original) = input(directory.path());
    let copy = directory.path().join("copy.bin");
    let output = run(
        &host,
        &module,
        &[
            "--mode",
            "hex",
            "--extension-block",
            "10:20",
            "--hem-answer",
            "1",
            "--hem-answer",
            "hex:A5 5A",
            "--extension-copy",
            copy.to_str().unwrap(),
        ],
        &file,
    );
    let report = report(&output);
    assert_eq!(report["module"]["name"], "hiewbie test module");
    assert_eq!(report["module"]["sdk"], "0.54");
    assert_eq!(report["result"], 0);
    assert_eq!(report["set_offset"], "10");
    assert_eq!(report["set_mode"], "hex");
    assert_eq!(report["exchanges"][1]["service"], "GetStringDual");
    assert_eq!(report["proposed_edit"]["ranges"], 1);
    assert_eq!(report["proposed_edit"]["changed_bytes"], "16");
    let mut expected = original.clone();
    for (index, byte) in expected[0x10..0x20].iter_mut().enumerate() {
        *byte ^= [0xA5, 0x5A][index % 2];
    }
    assert_eq!(std::fs::read(&copy).unwrap(), expected);
    assert_eq!(std::fs::read(&file).unwrap(), original);
}

#[test]
fn a_read_only_file_refuses_the_write_and_a_failed_module_loses_its_writes() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, original) = input(directory.path());
    let output = run(
        &host,
        &module,
        &[
            "--read-only",
            "--mode",
            "hex",
            "--extension-block",
            "10:20",
            "--hem-answer",
            "1",
            "--hem-answer",
            "hex:FF",
        ],
        &file,
    );
    let refused = report(&output);
    assert_eq!(refused["result"], -17);
    assert_eq!(refused["error"], "the file is read-only (-17)");
    assert_eq!(refused["proposed_edit"], Value::Null);

    let output = run(&host, &module, &["--hem-answer", "4"], &file);
    let failed = report(&output);
    assert_eq!(failed["result"], -1);
    assert_eq!(failed["error"], "The fixture failed on purpose");
    assert_eq!(failed["proposed_edit"], Value::Null);
    let notes = failed["notes"].to_string();
    assert!(notes.contains("its writes were discarded"), "{notes}");
    assert_eq!(std::fs::read(&file).unwrap(), original);
}

#[test]
fn the_fixture_finds_marks_reports_and_waits() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let found = report(&run(
        &host,
        &module,
        &[
            "--hem-answer",
            "2",
            "--hem-answer",
            "needle",
            "--hem-answer",
            "Enter",
        ],
        &file,
    ));
    assert_eq!(found["set_offset"], "40");
    assert_eq!(
        found["exchanges"][2]["text"][0],
        "Found 2 times, first at 00000040"
    );

    let shown = report(&run(
        &host,
        &module,
        &[
            "--mode",
            "code",
            "--extension-block",
            "20:30",
            "--hem-answer",
            "F2",
            "--hem-answer",
            "Enter",
        ],
        &file,
    ));
    assert_eq!(shown["exchanges"][1]["service"], "Window");
    let lines = shown["exchanges"][1]["text"].to_string();
    for line in [
        "Hiew 8.63, SDK 0.54",
        "Mode code",
        "Length 00000100",
        "Block 00000020-0000002F",
    ] {
        assert!(lines.contains(line), "{lines}");
    }
    assert!(lines.contains("Version resource "), "{lines}");

    let waited = report(&run(
        &host,
        &module,
        &[
            "--hem-answer",
            "5",
            "--hem-answer",
            "Break",
            "--hem-answer",
            "Enter",
        ],
        &file,
    ));
    assert_eq!(waited["exchanges"][1]["text"][0], "Stopped");
}

/// Replace the only occurrence of `old` in `bytes` with `new` of the same length.
fn rename_import(bytes: &mut [u8], old: &[u8], new: &[u8]) {
    assert_eq!(old.len(), new.len());
    let found: Vec<usize> = bytes
        .windows(old.len())
        .enumerate()
        .filter(|(_, window)| window.eq_ignore_ascii_case(old))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(found.len(), 1, "the fixture must name {old:?} once");
    bytes[found[0]..found[0] + old.len()].copy_from_slice(new);
}

#[test]
fn a_dependency_beside_the_helper_loads_and_a_missing_one_is_named() {
    let Some((host, module)) = fixture() else {
        return;
    };
    // The HIEW layout: the program folder holds the helper and companion
    // DLLs; the module sits in a Hem folder below it.
    let directory = tempfile::tempdir().unwrap();
    let program = directory.path().join("hiewbie");
    let modules = program.join("Hem");
    std::fs::create_dir_all(&modules).unwrap();
    let helper = program.join("hiewbie-hem-host.exe");
    std::fs::copy(&host, &helper).unwrap();
    let mut bytes = std::fs::read(&module).unwrap();
    rename_import(&mut bytes, b"version.dll", b"hbcompa.dll");
    let renamed = modules.join("fixture.hem");
    std::fs::write(&renamed, &bytes).unwrap();
    let (file, _) = input(directory.path());
    let helper = helper.to_str().unwrap();
    let renamed = renamed.to_str().unwrap();

    let missing = run(helper, renamed, &["--hem-answer", "Esc"], &file);
    assert!(!missing.status.success());
    let error = String::from_utf8_lossy(&missing.stderr);
    assert!(
        error.contains("The module needs hbcompa.dll, which Windows cannot find"),
        "{error}"
    );

    // A renamed copy of the system DLL plays the companion DLL.
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    std::fs::copy(
        Path::new(&system).join(r"SysWOW64\version.dll"),
        program.join("hbcompa.dll"),
    )
    .unwrap();
    let shown = report(&run(
        helper,
        renamed,
        &["--hem-answer", "3", "--hem-answer", "Enter"],
        &file,
    ));
    let lines = shown["exchanges"][1]["text"].to_string();
    assert!(lines.contains("Version resource "), "{lines}");
}
