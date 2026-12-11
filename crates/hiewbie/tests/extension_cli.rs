use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

const NOP_ID: &str = "int3-to-nop";

fn invoke(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .current_dir(directory)
        .env("XDG_CONFIG_HOME", directory)
        .env("XDG_STATE_HOME", directory)
        .env("APPDATA", directory)
        .env("LOCALAPPDATA", directory)
        .stdin(Stdio::null())
        .args(arguments)
        .output()
        .unwrap()
}

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins")
        .join(name)
        .join(format!("{name}.hxe"))
}

fn manifest_field(name: &str, field: &str) -> String {
    fs::read_to_string(example(name))
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{field}=")).map(str::to_owned))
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

fn refusal(output: &Output) -> String {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// Store a decision as the editor does.
fn decide(directory: &Path, sha256: &str, decision: &str) {
    let directory = directory.join("hiewbie");
    fs::create_dir_all(&directory).unwrap();
    let saved = json!({
        "version": 1,
        "extensions": [{"id": NOP_ID, "sha256": sha256, "decision": decision}],
    });
    fs::write(
        directory.join("extension-grants.json"),
        serde_json::to_vec(&saved).unwrap(),
    )
    .unwrap();
}

#[test]
fn an_analysis_reports_file_offsets_as_text_and_json() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut bytes = vec![0x90; 0x40];
    bytes[0x20..0x24].fill(0xCC);
    fs::write(root.join("runs.bin"), &bytes).unwrap();
    let manifest = example("int3-runs");
    let manifest = manifest.to_str().unwrap();

    let arguments = ["--run-extension", manifest, "--offset", "10", "runs.bin"];
    let text = invoke(root, &arguments);
    assert!(
        text.status.success(),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.contains("Input: window FO 0000000000000010+30"),
        "{text}"
    );
    assert!(text.contains("  FO 0000000000000020+4 "), "{text}");

    let json = report(&invoke(root, &[&arguments[..], &["--json"]].concat()));
    assert_eq!(json["schema_version"], 1);
    assert_eq!(
        json["extension"]["sha256"],
        manifest_field("int3-runs", "sha256")
    );
    assert_eq!(
        json["input"],
        json!({"kind": "window", "offset": "16", "length": "48"})
    );
    assert_eq!(json["findings"][0]["offset"], "32");
    assert_eq!(json["findings"][0]["length"], "4");
    assert_eq!(json["findings"].as_array().unwrap().len(), 1);
    assert_eq!(json["proposed_edit"], Value::Null);

    // This module starts at the cursor, so a block would be ignored.
    let block = invoke(
        root,
        &[
            "--run-extension",
            manifest,
            "--extension-block",
            "10:30",
            "runs.bin",
        ],
    );
    assert!(refusal(&block).contains("does not analyze a block"));
    assert_eq!(fs::read(root.join("runs.bin")).unwrap(), bytes);
}

#[test]
fn a_view_row_keeps_its_checked_target() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // One stored entry named "a" with no data, its directory and end record.
    let mut archive = vec![0x90; 0x100];
    let local = archive.len() as u32;
    archive.extend(b"PK\x03\x04");
    archive.extend([0; 22]);
    archive.extend([1, 0, 0, 0, b'a']);
    let directory_at = archive.len() as u32;
    archive.extend(b"PK\x01\x02");
    archive.extend([0; 24]);
    archive.extend([1, 0]);
    archive.extend([0; 12]);
    archive.extend((local - 0x100).to_le_bytes());
    archive.push(b'a');
    let directory_len = archive.len() as u32 - directory_at;
    archive.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    archive.extend(directory_len.to_le_bytes());
    archive.extend((directory_at - 0x100).to_le_bytes());
    archive.extend([0, 0]);
    fs::write(root.join("a.zip"), &archive).unwrap();

    let manifest = example("zip-entries");
    let json = report(&invoke(
        root,
        &[
            "--json",
            "--run-extension",
            manifest.to_str().unwrap(),
            "a.zip",
        ],
    ));
    assert_eq!(
        json["input"],
        json!({"kind": "document", "offset": "0", "length": archive.len().to_string()})
    );
    let rows = json["view"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{json}");
    assert!(rows[0]["text"].as_str().unwrap().ends_with(" a"), "{json}");
    assert_eq!(rows[0]["target"]["offset"], "256");
}

#[test]
fn an_edit_leaves_the_process_only_with_a_saved_decision() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut bytes = vec![0x55; 0x20];
    bytes[4..8].fill(0xCC);
    fs::write(root.join("in.bin"), &bytes).unwrap();
    let manifest = example("int3-to-nop");
    let manifest = manifest.to_str().unwrap();
    let preview = [
        "--run-extension",
        manifest,
        "--extension-block",
        "0:20",
        "in.bin",
    ];
    let copy = [&preview[..], &["--extension-copy", "out.bin"]].concat();

    // Looking at the proposal needs no decision.
    let json = report(&invoke(root, &[&preview[..], &["--json"]].concat()));
    assert_eq!(
        json["proposed_edit"],
        json!({
            "offset": "4",
            "length": "4",
            "changed_bytes": 4,
            "changed_ranges": 1,
            "approval": "required",
            "copied": false,
        })
    );
    assert!(refusal(&invoke(root, &copy)).contains("approval required"));

    // A decision belongs to one module and never to a changed one.
    decide(root, &"0".repeat(64), "allow");
    assert!(refusal(&invoke(root, &copy)).contains("approval required"));
    let sha256 = manifest_field("int3-to-nop", "sha256");
    decide(root, &sha256, "deny");
    assert!(refusal(&invoke(root, &copy)).contains("edit denied"));
    assert!(!root.join("out.bin").exists());

    decide(root, &sha256, "allow");
    let json = report(&invoke(root, &[&copy[..], &["--json"]].concat()));
    assert_eq!(json["proposed_edit"]["approval"], "allowed");
    assert_eq!(json["proposed_edit"]["copied"], true);
    let mut expected = bytes.clone();
    expected[4..8].fill(0x90);
    assert_eq!(fs::read(root.join("out.bin")).unwrap(), expected);
    assert_eq!(fs::read(root.join("in.bin")).unwrap(), bytes);

    // An existing file is never replaced, and no change means no copy.
    assert!(refusal(&invoke(root, &copy)).contains("already exists"));
    assert_eq!(fs::read(root.join("out.bin")).unwrap(), expected);
    let unchanged = invoke(
        root,
        &[
            "--run-extension",
            manifest,
            "--extension-block",
            "8:20",
            "--extension-copy",
            "none.bin",
            "in.bin",
        ],
    );
    assert!(refusal(&unchanged).contains("no change"));
    assert!(!root.join("none.bin").exists());
    let same = invoke(
        root,
        &[&preview[..], &["--extension-copy", "in.bin"]].concat(),
    );
    assert!(refusal(&same).contains("outside the original file"));
    assert_eq!(fs::read(root.join("in.bin")).unwrap(), bytes);
}

#[test]
fn invalid_requests_fail_before_the_module_runs() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("in.bin"), [0xCC; 16]).unwrap();
    let runs = example("int3-runs");
    let runs = runs.to_str().unwrap();
    let nops = example("int3-to-nop");
    let nops = nops.to_str().unwrap();
    for (arguments, expected) in [
        (
            vec!["--extension-block", "0:4", "in.bin"],
            "require --run-extension",
        ),
        (
            vec!["--run-extension", runs, "--dump", "in.bin"],
            "mutually exclusive",
        ),
        (
            vec![
                "--run-extension",
                runs,
                "--extension-block",
                "4:4",
                "in.bin",
            ],
            "--extension-block requires increasing file offsets",
        ),
        (
            vec![
                "--run-extension",
                runs,
                "--extension-block",
                "0:4",
                "--extension-copy",
                "out.bin",
                "in.bin",
            ],
            "declares capability=edit",
        ),
        (
            vec![
                "--run-extension",
                nops,
                "--read-only",
                "--extension-copy",
                "out.bin",
                "in.bin",
            ],
            "--read-only",
        ),
        (vec!["--run-extension", runs], "a file is required"),
    ] {
        let message = refusal(&invoke(root, &arguments));
        assert!(message.contains(expected), "{arguments:?}: {message}");
    }

    // This module asks for a block, and the command line cannot guess one.
    let missing = invoke(root, &["--run-extension", nops, "in.bin"]);
    assert!(refusal(&missing).contains("--extension-block START:END"));
    let outside = invoke(
        root,
        &[
            "--run-extension",
            nops,
            "--extension-block",
            "0:11",
            "in.bin",
        ],
    );
    assert!(
        refusal(&outside).contains("exceeds document length"),
        "{outside:?}"
    );

    // A module that does not match its manifest never runs.
    for extension in ["hxe", "wasm"] {
        let name = format!("int3-runs.{extension}");
        fs::copy(
            example("int3-runs").with_extension(extension),
            root.join(name),
        )
        .unwrap();
    }
    let mut module = fs::read(root.join("int3-runs.wasm")).unwrap();
    *module.last_mut().unwrap() ^= 1;
    fs::write(root.join("int3-runs.wasm"), module).unwrap();
    let changed = invoke(root, &["--run-extension", "int3-runs.hxe", "in.bin"]);
    assert!(refusal(&changed).contains("SHA-256"), "{changed:?}");

    // Version 1 manifests name a built-in command, not a module.
    fs::write(
        root.join("builtin.hxe"),
        "hiewbie-extension 1\nid=one\nname=One\noperation=invert-block\n",
    )
    .unwrap();
    let builtin = invoke(root, &["--run-extension", "builtin.hxe", "in.bin"]);
    assert!(
        refusal(&builtin).contains("built-in command"),
        "{builtin:?}"
    );
}
