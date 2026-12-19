//! `--run-hem` with the 32-bit helper and the fixture module.
//!
//! The Windows CI job builds `hiewbie-hem-host` and `hiewbie-hem-fixture` for
//! i686-pc-windows-msvc and names them in `HIEWBIE_HEM_HOST` and
//! `HIEWBIE_HEM_FIXTURE`. Without them the tests that run the module return
//! early; the command line checks run everywhere.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

#[path = "../../../tests/fixtures/te_images.rs"]
#[allow(dead_code)]
mod te;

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

/// The portable child and generated fixture, when the Windows qualification
/// job selected that backend explicitly.
fn portable_fixture() -> Option<(String, String)> {
    let host = std::env::var("HIEWBIE_HEM_HOST").ok()?;
    let module = std::env::var("HIEWBIE_PORTABLE_HEM_FIXTURE").ok()?;
    Path::new(&host)
        .file_stem()?
        .to_string_lossy()
        .contains("portable-host")
        .then_some((host, module))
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
    let output = hiewbie()
        .args(["--hem-peer", "peer.hem", "x.bin"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--hem-peer requires --run-hem"));
    for seconds in ["0", "3601", "x"] {
        let output = hiewbie()
            .args(["--run-hem", "m.hem", "--hem-timeout", seconds, "x.bin"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("--hem-timeout requires seconds from 1 to 3600")
        );
    }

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
    assert_eq!(report["module"]["sdk"], "0.52");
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
fn a_generated_unqualified_module_reads_and_proposes_a_reviewed_edit() {
    let Some((host, module)) = portable_fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let mut module_bytes = std::fs::read(module).unwrap();
    // A PE overlay is legitimate, but changes the artifact identity. The
    // portable child must therefore run this copy through the generic
    // best-effort policy, not a fixture-only or SHA-bound profile.
    module_bytes.extend_from_slice(b"unqualified portable HEM probe");
    let module = directory.path().join("unqualified-fixture.hem");
    std::fs::write(&module, module_bytes).unwrap();
    let (file, original) = input(directory.path());
    let copy = directory.path().join("reviewed.bin");
    let output = run(
        &host,
        module.to_str().unwrap(),
        &[
            "--mode",
            "hex",
            "--extension-block",
            "10:20",
            "--hem-answer",
            "1",
            "--hem-answer",
            "hex:A5",
            "--extension-copy",
            copy.to_str().unwrap(),
        ],
        &file,
    );
    let report = report(&output);
    assert_eq!(
        report["module"]["portable_status"]["status"], "Best effort",
        "{report}"
    );
    assert_eq!(report["result"], 0, "{report}");
    assert_eq!(report["proposed_edit"]["ranges"], 1, "{report}");
    assert_eq!(report["proposed_edit"]["changed_bytes"], "16", "{report}");
    let mut expected = original.clone();
    for byte in &mut expected[0x10..0x20] {
        *byte ^= 0xA5;
    }
    assert_eq!(std::fs::read(copy).unwrap(), expected);
    assert_eq!(std::fs::read(file).unwrap(), original);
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
        "Hiew 8.63, SDK 0.52",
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

#[test]
fn one_fixture_invocation_may_ask_two_questions_in_sequence() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, original) = input(directory.path());
    let output = report(&run(
        &host,
        &module,
        &[
            "--hem-answer",
            "25",
            "--hem-answer",
            "Enter",
            "--hem-answer",
            "Esc",
        ],
        &file,
    ));

    assert_eq!(output["result"], 27, "{output}");
    assert_eq!(output["exchanges"][0]["service"], "Menu", "{output}");
    assert_eq!(
        output["exchanges"][1]["text"][0], "First prompt in one invocation",
        "{output}"
    );
    assert_eq!(
        output["exchanges"][2]["text"][0], "Second prompt in one invocation",
        "{output}"
    );
    assert_eq!(std::fs::read(file).unwrap(), original);
}

/// Replace the only occurrence of `old` in `bytes` with `new` of the same length.
fn replace_once(bytes: &mut [u8], old: &[u8], new: &[u8]) {
    assert_eq!(old.len(), new.len());
    let found: Vec<usize> = bytes
        .windows(old.len())
        .enumerate()
        .filter(|(_, window)| window.eq_ignore_ascii_case(old))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(found.len(), 1, "the fixture must hold {old:?} once");
    bytes[found[0]..found[0] + old.len()].copy_from_slice(new);
}

fn replace_import(bytes: &mut [u8], old: &[u8], new: &[u8]) {
    assert!(
        new.len() < old.len(),
        "the replacement needs a trailing zero"
    );
    let mut padded = vec![0; old.len()];
    padded[..new.len()].copy_from_slice(new);
    replace_once(bytes, old, &padded);
}

#[test]
fn a_complete_sdk_050_file_mask_runs_on_newer_te_formats() {
    let Some((host, fixture)) = portable_fixture().or_else(fixture) else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let te32 = directory.path().join("te32.bin");
    let te64 = directory.path().join("te64.bin");
    std::fs::write(&te32, te::te32()).unwrap();
    std::fs::write(&te64, te::te64()).unwrap();
    let pe32 = two_section_pe(directory.path());

    // Rewrite only the generated fixture's registration, without giving a
    // changed module a qualified artifact identity or broader host authority.
    let original = std::fs::read(fixture).unwrap();
    let original_flags = (0x0003_ffd8_u32 | 7).to_le_bytes();
    for (name, flags, accepted) in [
        ("complete", 0x0000_ffd8_u32 | 2, true),
        ("incomplete", (0x0000_ffd8_u32 & !0x8000) | 2, false),
        ("pe-only", 0x0200 | 2, false),
    ] {
        let mut bytes = original.clone();
        replace_once(&mut bytes, &original_flags, &flags.to_le_bytes());
        let module = directory.path().join(format!("{name}.hem"));
        std::fs::write(&module, bytes).unwrap();
        let files = if accepted {
            vec![&te32, &te64, &pe32]
        } else {
            vec![&te64]
        };
        for file in files {
            let source = std::fs::read(file).unwrap();
            let output = run(
                &host,
                module.to_str().unwrap(),
                &[
                    "--mode",
                    "hex",
                    "--extension-block",
                    "10:20",
                    "--hem-answer",
                    "1",
                    "--hem-answer",
                    "hex:A5",
                ],
                file,
            );
            if accepted {
                let shown = report(&output);
                assert_eq!(shown["result"], 0, "{name}: {shown}");
                assert_eq!(
                    shown["proposed_edit"]["changed_bytes"], "16",
                    "{name}: {shown}"
                );
                assert_eq!(std::fs::read(file).unwrap(), source);
            } else {
                assert!(!output.status.success(), "{name} on {}", file.display());
                assert!(
                    String::from_utf8_lossy(&output.stderr)
                        .contains("the module does not support this kind of file"),
                    "{name}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(std::fs::read(file).unwrap(), source);
            }
        }
    }
}

#[test]
fn best_effort_probes_cannot_expand_host_authority() {
    let Some((host, module)) = portable_fixture() else {
        return;
    };
    struct Probe {
        name: &'static str,
        answer: &'static str,
        imports: &'static [(&'static [u8], &'static [u8])],
        operation: &'static [&'static str],
    }
    let probes = [
        Probe {
            name: "file",
            // The final fixture menu item opens a file above the document directory.
            answer: "27",
            imports: &[],
            operation: &["CreateFileA", "filesystem"],
        },
        Probe {
            name: "process",
            answer: "10",
            imports: &[(b"GetProcessDEPPolicy", b"CreateProcessA")],
            operation: &["CreateProcessA", "process"],
        },
        Probe {
            name: "device",
            answer: "F2",
            imports: &[
                (b"version.dll", b"hid.dll"),
                (b"GetFileVersionInfoSizeW", b"HidD_GetAttributes"),
            ],
            operation: &["hid.dll", "HidD_GetAttributes", "device"],
        },
        Probe {
            name: "console",
            answer: "F2",
            imports: &[
                (b"version.dll", b"condrv.dll"),
                (b"GetFileVersionInfoSizeW", b"ConsoleControl"),
            ],
            operation: &["condrv.dll", "ConsoleControl", "console"],
        },
        Probe {
            name: "gui",
            answer: "F2",
            imports: &[
                (b"version.dll", b"user32.dll"),
                (b"GetFileVersionInfoSizeW", b"MessageBoxA"),
            ],
            operation: &["user32.dll", "MessageBoxA", "GUI"],
        },
        Probe {
            name: "network",
            answer: "F2",
            imports: &[
                (b"version.dll", b"ws2_32.dll"),
                (b"GetFileVersionInfoSizeW", b"WSAStartup"),
            ],
            operation: &["ws2_32.dll", "WSAStartup", "network"],
        },
        Probe {
            name: "unknown",
            answer: "F2",
            imports: &[
                (b"version.dll", b"bogus.dll"),
                (b"GetFileVersionInfoSizeW", b"HiewbieMissingShim"),
            ],
            operation: &["bogus.dll", "HiewbieMissingShim", "unknown"],
        },
    ];
    let source = std::fs::read(module).unwrap();
    let directory = tempfile::tempdir().unwrap();

    for probe in probes {
        let mut bytes = source.clone();
        // The extra byte makes every generated image unqualified even when a
        // future fixture digest is retained as qualification evidence.
        bytes.push(0xA5);
        for &(old, new) in probe.imports {
            replace_import(&mut bytes, old, new);
        }
        let module = directory.path().join(format!("{}-probe.hem", probe.name));
        std::fs::write(&module, bytes).unwrap();
        let case = directory.path().join(probe.name);
        std::fs::create_dir(&case).unwrap();
        let (file, original) = input(&case);
        let denied_file = directory.path().join("ungranted.bin");
        let output = run(
            &host,
            module.to_str().unwrap(),
            &["--hem-answer", probe.answer],
            &file,
        );
        if probe.name == "file" {
            assert_eq!(std::fs::read(&file).unwrap(), original);
            assert!(!denied_file.exists(), "out-of-scope file was created");
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                report["exchanges"][0]["text"][26], "Probe an ungranted file",
                "the authority probe selected a different fixture menu item: {report}"
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("CreateFileA failed"),
                "the ungranted file access did not fail visibly: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
        assert!(
            !output.status.success(),
            "{} probe unexpectedly succeeded: {}",
            probe.name,
            String::from_utf8_lossy(&output.stdout)
        );
        let diagnostic = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(
            probe
                .operation
                .iter()
                .any(|needle| diagnostic.contains(needle)),
            "{} probe did not name its denied operation: {diagnostic}",
            probe.name
        );
        assert!(
            diagnostic.contains("probe.hem"),
            "{} probe did not identify its module: {diagnostic}",
            probe.name
        );
        assert_eq!(std::fs::read(file).unwrap(), original, "{}", probe.name);
        if let Ok(report) = serde_json::from_slice::<Value>(&output.stdout) {
            assert_eq!(report["proposed_edit"], Value::Null, "{report}");
        }
    }
}

#[test]
fn portable_fixture_creates_only_the_explicit_output_file() {
    let Some((host, module)) = portable_fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, original) = input(directory.path());
    let target = directory.path().join("report.txt");
    let answer = format!("text:{}", target.display());
    let output = run(
        &host,
        &module,
        &["--hem-answer", "26", "--hem-answer", &answer],
        &file,
    );
    let report = report(&output);

    assert_eq!(report["result"], 0, "{report}");
    assert!(report["proposed_edit"].is_null(), "{report}");
    assert_eq!(std::fs::read(&file).unwrap(), original);
    assert_eq!(std::fs::read(&target).unwrap(), b"portable HEM report\r\n");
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
    replace_once(&mut bytes, b"version.dll", b"hbcompa.dll");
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

#[test]
fn a_named_peer_serves_hem2hem_calls_and_an_absent_one_is_noted() {
    let Some((host, module)) = fixture() else {
        return;
    };
    // A copy with another short name plays a second module. It is a separate
    // DLL, so it has its own handle and state.
    let directory = tempfile::tempdir().unwrap();
    let mut bytes = std::fs::read(&module).unwrap();
    replace_once(&mut bytes, b"hiewbie fixture\0", b"hiewbie peer\0\0\0\0");
    let peer = directory.path().join("peer.hem");
    std::fs::write(&peer, &bytes).unwrap();
    let (file, _) = input(directory.path());
    let call = [
        "--hem-answer",
        "6",
        "--hem-answer",
        "hiewbie peer",
        "--hem-answer",
        "Enter",
    ];

    let absent = report(&run(&host, &module, &call, &file));
    assert_eq!(
        absent["exchanges"][2]["text"][0],
        "No gate for hiewbie peer (-11)"
    );
    assert_eq!(
        absent["hem2hem"],
        serde_json::json!([{"requested": "hiewbie peer", "result": -11}])
    );
    assert!(absent.get("peers").is_none());

    let mut arguments = vec!["--hem-peer", peer.to_str().unwrap()];
    arguments.extend(call);
    let served = report(&run(&host, &module, &arguments, &file));
    // The peer read the document through its own handle, 2.
    assert_eq!(
        served["exchanges"][2]["text"][0],
        "hiewbie peer answered 256 from handle 2"
    );
    assert_eq!(served["peers"][0]["short_name"], "hiewbie peer");
    assert_eq!(
        served["hem2hem"],
        serde_json::json!([{"requested": "hiewbie peer", "result": 0}])
    );
    assert_eq!(served["peers"][0]["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(served["notes"], serde_json::json!([]));
}

#[test]
fn a_silent_module_is_stopped_and_still_reported() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, bytes) = input(directory.path());
    let started = std::time::Instant::now();
    let output = run(
        &host,
        &module,
        &["--hem-timeout", "2", "--hem-answer", "7"],
        &file,
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
    assert!(!output.status.success());
    let stopped = "the module did not answer for 2 seconds and was stopped";
    assert!(String::from_utf8_lossy(&output.stderr).contains(stopped));
    let shown: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(shown["result"], Value::Null);
    assert_eq!(shown["error"], stopped);
    assert_eq!(shown["exchanges"][0]["answer"], "7");
    assert_eq!(shown["proposed_edit"], Value::Null);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
}

#[test]
fn names_and_colors_a_module_proposes_are_reported_and_not_stored() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, bytes) = input(directory.path());
    let labeled = report(&run(
        &host,
        &module,
        &[
            "--offset",
            "40",
            "--hem-answer",
            "8",
            "--hem-answer",
            "Enter",
        ],
        &file,
    ));
    // The fixture reads back its own name, finds it, counts one name (the
    // temporary one is deleted) and names a local address, which is the file
    // offset in a raw file.
    assert_eq!(
        labeled["exchanges"][1]["text"][0],
        "Got fixture name, found 40, 1 names, local fixture local at 42"
    );
    assert_eq!(
        labeled["labels"],
        serde_json::json!([
            {"kind": "name", "offset": "40", "text": "fixture name"},
            {"kind": "comment", "offset": "41", "text": "fixture comment"},
            {"kind": "name", "offset": "42", "local": "42", "text": "fixture local"}
        ])
    );
    assert_eq!(
        labeled["colors"],
        serde_json::json!([{"offset": "40", "length": "4", "attribute": "9F", "color": "cyan"}])
    );
    assert_eq!(labeled["notes"], serde_json::json!([]));
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    let sidecars = std::fs::read_dir(directory.path())
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".hiewbie-meta.json")
        })
        .count();
    assert_eq!(sidecars, 0);

    // A read-only file takes names too.
    let read_only = report(&run(
        &host,
        &module,
        &[
            "--read-only",
            "--offset",
            "40",
            "--hem-answer",
            "8",
            "--hem-answer",
            "Enter",
        ],
        &file,
    ));
    assert_eq!(read_only["labels"], labeled["labels"]);
}

#[test]
fn the_module_shares_the_editors_console() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let output = report(&run(
        &host,
        &module,
        &["--hem-answer", "9", "--hem-answer", "Enter"],
        &file,
    ));
    // Entropy Analyzer and PInvoker find HIEW's window through the console
    // title, which needs the editor's console. A console of the helper's own
    // would hold only the helper.
    let text = output["exchanges"][1]["text"][0].as_str().unwrap();
    let count: u32 = text
        .strip_prefix("Console shared by ")
        .and_then(|rest| rest.strip_suffix(" processes"))
        .and_then(|count| count.parse().ok())
        .unwrap_or_else(|| panic!("{text}"));
    assert!(count >= 2, "{text}");
}

#[test]
fn data_execution_prevention_follows_the_modules_own_mark() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let answers = ["--hem-answer", "10", "--hem-answer", "Enter"];
    let dep = |output: &Value| {
        output["exchanges"][1]["text"][0]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let notes = |output: &Value| output["notes"].to_string();

    // The fixture is linked with the DEP-compatible mark, as current
    // linkers do by default: the helper keeps DEP on, for good.
    let marked = report(&run(&host, &module, &answers, &file));
    assert_eq!(dep(&marked), "DEP flags 1, permanent 1");
    assert!(
        !notes(&marked).contains("Data execution prevention"),
        "{marked}"
    );

    // A module from before DEP lacks the mark, and the helper runs it with
    // DEP off, saying so.
    let mut bytes = std::fs::read(&module).unwrap();
    let header = u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize;
    let characteristics = header + 24 + 70;
    let value = u16::from_le_bytes([bytes[characteristics], bytes[characteristics + 1]]);
    assert_ne!(value & 0x0100, 0, "the fixture should carry the mark");
    bytes[characteristics..characteristics + 2].copy_from_slice(&(value & !0x0100).to_le_bytes());
    let old = directory.path().join("old.hem");
    std::fs::write(&old, &bytes).unwrap();
    let unmarked = report(&run(&host, old.to_str().unwrap(), &answers, &file));
    assert_eq!(dep(&unmarked), "DEP flags 0, permanent 0");
    assert!(
        notes(&unmarked).contains(
            "Data execution prevention is off for this run: old.hem is not marked compatible with it"
        ),
        "{unmarked}"
    );
}

/// A module that registers only its Hem2Hem gate serves other modules: the
/// runner loads it, says so, and changes nothing. Before the F11-10 decision
/// the helper refused its registration.
#[test]
fn a_hem2hem_only_module_registers_and_does_not_run_alone() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, original) = input(directory.path());
    let mut bytes = std::fs::read(&module).unwrap();
    let marker = bytes
        .windows(14)
        .position(|window| window == b"hiewbie-peer-0")
        .expect("the fixture's peer marker");
    bytes[marker + 13] = b'1';
    let peer = directory.path().join("peer.hem");
    std::fs::write(&peer, &bytes).unwrap();
    let output = run(&host, peer.to_str().unwrap(), &[], &file);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains(
            "hiewbie peer: it serves other HEM modules through Hem2Hem and has no entry point \
             to run on its own; name it with --hem-peer for a module that calls it"
        ),
        "{error}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), original);
}

#[test]
fn a_crash_names_the_module_and_the_offset() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, original) = input(directory.path());
    let output = run(&host, &module, &["--hem-answer", "11"], &file);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    let name = Path::new(&module).file_name().unwrap().to_str().unwrap();
    assert!(
        error.contains(&format!(
            "the module crashed (exception C0000005 at {name}+"
        )),
        "{error}"
    );
    assert!(error.contains(", writing 00000010)"), "{error}");
    // The report still shows what the module did before the crash.
    let crash_report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        crash_report["exchanges"][0]["service"], "Menu",
        "{crash_report}"
    );
    assert!(
        crash_report["error"]
            .as_str()
            .is_some_and(|text| text.starts_with("the module crashed (exception C0000005 at ")),
        "{crash_report}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), original);

    // A crashed helper must not change the document or prevent a later
    // invocation of the same module.
    let copy = directory.path().join("after-crash.bin");
    let recovered = report(&run(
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
            "hex:FF",
            "--extension-copy",
            copy.to_str().unwrap(),
        ],
        &file,
    ));
    assert_eq!(recovered["result"], 0, "{recovered}");
    assert_eq!(recovered["proposed_edit"]["changed_bytes"], "16");
    let mut expected = original.clone();
    for byte in &mut expected[0x10..0x20] {
        *byte ^= 0xFF;
    }
    assert_eq!(std::fs::read(copy).unwrap(), expected);
    assert_eq!(std::fs::read(file).unwrap(), original);
}

#[test]
fn a_menu_may_list_tens_of_thousands_of_lines() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let answers = [
        "--hem-answer",
        "12",
        "--hem-answer",
        "30000",
        "--hem-answer",
        "Enter",
    ];
    let output = report(&run(&host, &module, &answers, &file));
    // WhereComesFrom lists every reference in a file as one menu.
    let lines = output["exchanges"][1]["text"].as_array().unwrap();
    assert_eq!(lines.len(), 30_000);
    assert_eq!(lines[29_999], "Line 30000");
    assert_eq!(output["exchanges"][2]["text"][0], "Chose 30000", "{output}");
}

#[test]
fn an_invalid_free_fails_the_call_and_the_module_goes_on() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let answers = ["--hem-answer", "13", "--hem-answer", "Enter"];
    // LoadMapEx frees an invalid pointer after it fails to load a map file.
    // In a program whose subsystem version is 6 or higher, Windows would end
    // the helper with C0000374 instead.
    let output = report(&run(&host, &module, &answers, &file));
    assert_eq!(
        output["exchanges"][1]["text"][0], "HeapFree of an invalid pointer returned 0",
        "{output}"
    );
}

#[test]
fn a_module_may_call_the_gateway_from_a_thread_of_its_own() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    // HiewLua reads the file for TempLuator from SciView's window thread.
    // A gateway that served only the thread that called the module refused
    // the read with -8, "another module's handle".
    let answers = ["--hem-answer", "17", "--hem-answer", "Enter"];
    let output = report(&run(&host, &module, &answers, &file));
    assert_eq!(
        output["exchanges"][1]["text"][0], "Read on another thread: 00 01 02 03",
        "{output}"
    );
}

/// A PE32 file with the section layout of the HEM reference kit's pe.exe:
/// .text at RVA 1000 (file 400, virtual size 300) and .rdata at RVA 2000
/// (file 800, virtual size 100), image base 400000.
fn two_section_pe(directory: &Path) -> PathBuf {
    let mut bytes = vec![0u8; 0xA00];
    let mut put = |at: usize, value: &[u8]| bytes[at..at + value.len()].copy_from_slice(value);
    put(0, b"MZ");
    put(0x3C, &0x80u32.to_le_bytes());
    put(0x80, b"PE\0\0");
    put(0x84, &0x014Cu16.to_le_bytes());
    put(0x86, &2u16.to_le_bytes());
    put(0x94, &0xE0u16.to_le_bytes());
    put(0x96, &0x0102u16.to_le_bytes());
    let optional = 0x98;
    for (at, value) in [
        (0, 0x010B),
        (4, 0x400),
        (16, 0x1000),
        (20, 0x1000),
        (28, 0x0040_0000),
        (32, 0x1000),
        (36, 0x200),
        (40, 6),
        (48, 6),
        (56, 0x3000),
        (60, 0x400),
        (92, 16),
    ] {
        put(optional + at, &u32::to_le_bytes(value));
    }
    put(optional + 68, &3u16.to_le_bytes());
    let sections = optional + 0xE0;
    for (index, (name, virtual_size, address, size, offset, flags)) in [
        (b".text\0\0\0", 0x300, 0x1000, 0x400, 0x400, 0x6000_0020u32),
        (b".rdata\0\0", 0x100, 0x2000, 0x200, 0x800, 0x4000_0040),
    ]
    .into_iter()
    .enumerate()
    {
        let at = sections + 40 * index;
        put(at, name);
        for (field, value) in [
            (8, virtual_size),
            (12, address),
            (16, size),
            (20, offset),
            (36, flags),
        ] {
            put(at + field, &u32::to_le_bytes(value));
        }
    }
    let path = directory.join("two.exe");
    std::fs::write(&path, &bytes).unwrap();
    path
}

#[test]
fn portable_kiewtai_parses_and_unloads_without_runtime_notes() {
    let (Some(host), Some(module)) = (
        std::env::var("HIEWBIE_HEM_HOST").ok(),
        std::env::var("HIEWBIE_HEM_KIEWTAI").ok(),
    ) else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let file = two_section_pe(directory.path());
    let output = report(&run(
        &host,
        &module,
        &["--mode", "hex", "--hem-answer", "69"],
        &file,
    ));
    assert_eq!(output["result"], 0, "{output}");
    assert_eq!(output["notes"], serde_json::json!([]), "{output}");
    assert_eq!(
        output["labels"].as_array().map(Vec::len),
        Some(93),
        "{output}"
    );
    assert_eq!(
        output["colors"].as_array().map(Vec::len),
        Some(92),
        "{output}"
    );
}

#[test]
fn qualified_kiewtai_may_run_an_unrecorded_safe_parser() {
    let (Some(host), Some(module)) = (
        std::env::var("HIEWBIE_HEM_HOST").ok(),
        std::env::var("HIEWBIE_HEM_KIEWTAI").ok(),
    ) else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("one.gif");
    // A one-pixel GIF89a. The qualified trace records MicrosoftPe, not Gif;
    // selecting this parser proves that qualification evidence is not a
    // runtime scenario boundary.
    std::fs::write(
        &file,
        b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;",
    )
    .unwrap();
    let output = report(&run(
        &host,
        &module,
        &["--mode", "hex", "--hem-answer", "38"],
        &file,
    ));
    assert_eq!(output["module"]["portable_status"]["status"], "Qualified");
    assert_eq!(output["result"], 0, "{output}");
    assert_eq!(output["notes"], serde_json::json!([]), "{output}");
    assert!(
        output["labels"]
            .as_array()
            .is_some_and(|labels| !labels.is_empty()),
        "{output}"
    );
    assert!(
        output["colors"]
            .as_array()
            .is_some_and(|colors| !colors.is_empty()),
        "{output}"
    );
}

#[test]
fn local_to_global_takes_an_address_below_the_image_base_as_relative() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let file = two_section_pe(directory.path());
    // Item 20 shows Local2Global and Global2Local for fixed values, each as
    // value>answer/status. HIEW 8.63 gave the same answers for the kit's
    // pe.exe, where DFF is still in the file.
    let answers = ["--mode", "code", "--hem-answer", "20"];
    let output = report(&run(&host, &module, &answers, &file));
    let shown: Vec<&str> = output["exchanges"].as_array().unwrap()[1..]
        .iter()
        .map(|exchange| exchange["text"][0].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        shown,
        [
            "2010>810/0 402010>810/0 1100>500/0 401100>500/0 10>10/0 400010>10/0",
            "9000>-1/0 409000>-1/0 3FF000>-1/0 1FFF>-1/0 5000>-1/0",
            "500>401100/0 410>401010/0 10>400010/0 DFF>-1/0 E00>-1/0 10000>-1/0",
        ],
        "{output}"
    );
}

#[test]
fn keys_a_module_types_reach_the_console_input_and_the_report() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let mut command = hiewbie();
    command
        .env("HIEWBIE_HEM_HOST", &host)
        .args(["--run-hem", &module, "--json", "--hem-answer", "21"])
        .arg(&file);
    // A console of this run's own, without a window: a run of another test
    // that shares the job's console takes the keys that wait there.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = report(&command.output().unwrap());
    // Item 21 types Ctrl+Backspace into standard input, as Hiew Keyboard
    // Helper does. The helper pointed standard input at NUL, and the keys
    // were lost.
    let keys = output["console_keys"]
        .as_array()
        .unwrap_or_else(|| panic!("{output}"));
    let typed: Vec<(bool, &str, &str)> = keys
        .iter()
        .map(|key| {
            (
                key["pressed"].as_bool().unwrap(),
                key["virtual_key"].as_str().unwrap(),
                key["control"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        typed,
        [(true, "08", "0008"), (false, "08", "0008")],
        "{output}"
    );
}

#[test]
fn a_module_sees_the_editor_as_its_program() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    // Elevate restarts the program GetModuleFileName(NULL) names, which in
    // HIEW is HIEW. In the helper the call named the helper.
    let answers = ["--hem-answer", "18", "--hem-answer", "Enter"];
    let output = report(&run(&host, &module, &answers, &file));
    let shown = output["exchanges"][1]["text"][0]
        .as_str()
        .unwrap_or_default();
    let parts: Vec<&str> = shown.split(" | ").collect();
    let editor = std::fs::canonicalize(env!("CARGO_BIN_EXE_hiewbie")).unwrap();
    assert_eq!(parts.len(), 3, "{output}");
    for path in &parts[..2] {
        assert_eq!(
            std::fs::canonicalize(path).ok().as_ref(),
            Some(&editor),
            "{output}"
        );
    }
    // A short buffer gets what fits and a terminating zero; the result is
    // its size and the last error ERROR_INSUFFICIENT_BUFFER.
    let start = &parts[0][..3];
    assert_eq!(parts[2], format!("4 {start} 00 122"), "{output}");
}

#[test]
fn a_module_that_changes_the_file_itself_is_reported_and_gets_no_copy() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, mut expected) = input(directory.path());
    let copy = directory.path().join("copy.bin");
    // Item 15 writes 5A to the first byte with WriteFile and returns 0.
    let output = run(
        &host,
        &module,
        &[
            "--hem-answer",
            "15",
            "--extension-copy",
            copy.to_str().unwrap(),
        ],
        &file,
    );
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("the module changed the file itself; no copy written")
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["result"], 0);
    assert_eq!(report["file_changed"], true, "{report}");
    assert!(report.get("reload").is_none(), "{report}");
    let notes = report["notes"].to_string();
    assert!(notes.contains("on disk itself"), "{notes}");
    assert!(!copy.exists());
    expected[0] = 0x5A;
    assert_eq!(std::fs::read(&file).unwrap(), expected);
}

#[test]
fn a_module_may_change_the_file_through_a_view_and_ask_for_a_reload() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, mut expected) = input(directory.path());
    // Item 14 writes A5 to the first byte through a mapped view and returns
    // the reload flag, as CheckSumAdjust does.
    let output = report(&run(&host, &module, &["--hem-answer", "14"], &file));
    assert_eq!(output["result"], 0);
    assert_eq!(output["reload"], true, "{output}");
    assert_eq!(output["file_changed"], true, "{output}");
    expected[0] = 0xA5;
    assert_eq!(std::fs::read(&file).unwrap(), expected);
}

/// Past the 64 MiB that a stamp hashes, so that only the watch sees a write
/// that keeps the length and the modification time.
const LARGE: u64 = (64 << 20) + 4096;

/// The bytes of [`input`] at the start of a [`LARGE`] file.
fn large_input(directory: &Path) -> (PathBuf, Vec<u8>) {
    let (path, bytes) = input(directory);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_len(LARGE).unwrap();
    (path, bytes)
}

/// The first bytes of the file, as many as `like` has.
fn start_of(path: &Path, like: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut bytes = vec![0; like.len()];
    std::fs::File::open(path)
        .unwrap()
        .read_exact(&mut bytes)
        .unwrap();
    bytes
}

#[test]
fn writes_through_a_view_to_a_large_file_are_seen_with_or_without_a_reload_request() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, mut expected) = large_input(directory.path());
    let copy = directory.path().join("copy.bin");

    // A run that only reads and labels leaves the file as it was.
    let quiet = report(&run(
        &host,
        &module,
        &["--hem-answer", "8", "--hem-answer", "Enter"],
        &file,
    ));
    assert!(quiet.get("file_changed").is_none(), "{quiet}");
    assert!(quiet.get("file_unverified").is_none(), "{quiet}");

    // Item 14 writes A5 through a view and asks for a reload.
    let reloaded = report(&run(&host, &module, &["--hem-answer", "14"], &file));
    assert_eq!(reloaded["reload"], true, "{reloaded}");
    assert_eq!(reloaded["file_changed"], true, "{reloaded}");
    expected[0] = 0xA5;
    assert_eq!(start_of(&file, &expected), expected);

    // Item 19 writes 3C to the second byte through the gateway, then C3 to
    // the first one through a view, and asks for nothing. The gateway write
    // describes the bytes before, so it is dropped and no copy is written.
    let output = run(
        &host,
        &module,
        &[
            "--hem-answer",
            "19",
            "--extension-copy",
            copy.to_str().unwrap(),
        ],
        &file,
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("the module changed the file itself; no copy written"),
        "{stderr}"
    );
    let mixed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(mixed["result"], 0);
    assert_eq!(mixed["file_changed"], true, "{mixed}");
    assert!(mixed.get("reload").is_none(), "{mixed}");
    assert_eq!(mixed["proposed_edit"], Value::Null, "{mixed}");
    let notes = mixed["notes"].to_string();
    assert!(notes.contains("on disk itself"), "{notes}");
    assert!(
        notes.contains("describe the file before that change"),
        "{notes}"
    );
    assert!(!copy.exists());
    expected[0] = 0xC3;
    assert_eq!(start_of(&file, &expected), expected);
    assert_eq!(std::fs::metadata(&file).unwrap().len(), LARGE);
}

#[test]
fn a_module_that_hooks_console_output_changes_the_probe_screen() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let mut command = hiewbie();
    command
        .env("HIEWBIE_HEM_HOST", &host)
        .args(["--run-hem", &module, "--json", "--hem-answer", "22"])
        .arg(&file);
    // The probe goes to a hidden screen buffer of the run's own console.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = report(&command.output().unwrap());
    // Item 22 replaces WriteConsoleOutputW in the first import descriptor of
    // the program, as CURSOR does in HIEW, and adds intensity to the row of
    // the cursor cells. Before the helper offered HIEW's import layout, the
    // item found no such import.
    assert_eq!(output["result"], 0, "{output}");
    assert_eq!(
        output["hooks"],
        serde_json::json!(["WriteConsoleOutputW"]),
        "{output}"
    );
    assert_eq!(
        output["screen_changes"],
        serde_json::json!([
            {"row": 3, "first": 1, "last": 9, "attribute": "1F"},
            {"row": 3, "first": 10, "last": 11, "attribute": "79"},
            {"row": 3, "first": 12, "last": 78, "attribute": "1F"},
        ]),
        "{output}"
    );
}

#[test]
fn a_module_that_hooks_console_input_changes_the_probe_keys() {
    let Some((host, module)) = fixture() else {
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let (file, _) = input(directory.path());
    let mut command = hiewbie();
    command
        .env("HIEWBIE_HEM_HOST", &host)
        .args(["--run-hem", &module, "--json", "--hem-answer", "23"])
        .arg(&file);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = report(&command.output().unwrap());
    // Item 23 replaces ReadConsoleInputA in the first import descriptor of
    // the program, as KBD_CYR does in HIEW, and reads each key through its
    // own import. Left Ctrl with Left Shift switches it to capitals, so the
    // second F of the probe becomes a capital, pressed and released.
    assert_eq!(output["result"], 0, "{output}");
    assert_eq!(
        output["hooks"],
        serde_json::json!(["ReadConsoleInputA"]),
        "{output}"
    );
    assert_eq!(
        output["key_changes"],
        serde_json::json!([
            {"index": 6, "virtual_key": "46", "pressed": true, "before": "66", "after": "46"},
            {"index": 7, "virtual_key": "46", "pressed": false, "before": "66", "after": "46"},
        ]),
        "{output}"
    );
}
