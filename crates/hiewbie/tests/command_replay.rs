use std::fs;
use std::num::NonZeroU16;
use std::path::Path;
use std::process::{Command, Output};

use hiewbie_core::{
    AssemblyPadding, AssemblySpan, Command as EditCommand, Document, Editor, FileOffset,
    MemorySource, RowKey, ViewMode, formats::FileRange, instructions::DecodeMode,
};
use serde_json::{Value, json};

#[path = "../../../tests/fixtures/dos_images.rs"]
mod dos_images;
#[path = "../../../tests/fixtures/linear_images.rs"]
mod linear_images;

fn hiewbie() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
}

#[test]
fn replay_checks_recorded_aarch64_patch_beyond_the_initial_fingerprint() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("code.bin");
    let script_path = directory.path().join("patch.json");
    let mut original = vec![0x55; 144];
    original[128..132].copy_from_slice(&0xd65f_03c0_u32.to_le_bytes());
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    for command in [
        EditCommand::SetMode(ViewMode::Code),
        EditCommand::SetDecodeMode(Some(DecodeMode::Aarch64)),
    ] {
        editor.dispatch(command).unwrap();
    }
    editor.begin_recording().unwrap();
    editor
        .dispatch(EditCommand::Goto(FileOffset::new(128)))
        .unwrap();
    editor.dispatch(EditCommand::BeginEdit).unwrap();
    let patch = editor
        .preview_assembly_patch("b 88", 0, AssemblySpan::Explicit(8), AssemblyPadding::Nop)
        .unwrap();
    editor.apply_assembly_patch(&patch).unwrap();
    let mut script = editor.finish_recording().unwrap();
    for command in [EditCommand::Undo, EditCommand::Redo] {
        script.commands.push(command.request().unwrap());
    }
    let mut script = serde_json::to_value(script).unwrap();
    script["inspect"] = json!({"offset": 127, "length": 10});
    fs::write(&source, &original).unwrap();
    fs::write(&script_path, serde_json::to_vec(&script).unwrap()).unwrap();
    let replay = || {
        hiewbie()
            .arg("--replay-commands")
            .arg(&script_path)
            .arg(&source)
            .output()
            .unwrap()
    };
    let output = replay();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["bytes"],
        json!([0x55, 2, 0, 0, 0x14, 0x1f, 0x20, 3, 0xd5, 0x55])
    );
    assert_eq!(report["cursor"], "136");
    assert_eq!(report["commands_run"], 5);
    assert_eq!(fs::read(&source).unwrap(), original);

    original[135] = 0x99;
    fs::write(&source, &original).unwrap();
    let stale = replay();
    assert!(!stale.status.success());
    let error = String::from_utf8_lossy(&stale.stderr);
    assert!(
        error.contains("Recorded assembly span bytes have changed"),
        "{error}"
    );
    assert_eq!(fs::read(&source).unwrap(), original);
}

#[test]
fn command_catalog_exposes_arguments_and_frontend_effects() {
    let output = hiewbie().args(["--commands", "--json"]).output().unwrap();
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    let commands = report["commands"].as_array().unwrap();
    let find = |id: &str| commands.iter().find(|command| command["id"] == id).unwrap();
    assert_eq!(find("file.save")["execution"], "frontend");
    assert_eq!(find("file.save")["name"], "Save changes");
    assert!(
        find("analysis.find-references")["terms"]
            .as_array()
            .unwrap()
            .contains(&json!("xref"))
    );
    assert_eq!(find("file.save")["example"], Value::Null);
    assert_eq!(
        find("block.export")["example"]["steps"],
        json!([
            {"id": "block.select-file-range", "arguments": {"offset": "0x10", "length": "0x10"}},
            {"id": "block.export"}
        ])
    );
    assert_eq!(
        find("navigate.goto")["arguments"],
        json!([{"name": "offset", "kind": "file-offset", "required": true}])
    );
    assert_eq!(
        find("view.set-mode")["arguments"][0]["choices"],
        json!(["text", "hex", "code"])
    );
    assert!(
        !hiewbie()
            .args(["--commands", "--dump"])
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn replay_reports_checked_dos_references_in_the_load_relative_domain() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("references.exe");
    let script = directory.path().join("references.json");
    let image = dos_images::far_jump_mz();
    fs::write(&source, &image).unwrap();
    fs::write(
        &script,
        json!({
            "schema_version": 1,
            "read_only": true,
            "commands": [
                {"id":"view.set-mode","arguments":{"mode":"code"}},
                {"id":"navigate.goto","arguments":{"offset":dos_images::LOAD + 0x14}},
                {"id":"analysis.reference-list","arguments":{"scope":"region"}}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let output = hiewbie()
        .arg("--replay-commands")
        .arg(&script)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let references = &report["references"];
    assert_eq!(references["state"], "complete");
    assert_eq!(references["domain"], "dos");
    assert_eq!(references["scope"], "region");
    assert_eq!(references["start"], (dos_images::LOAD + 0x30).to_string());
    assert_eq!(references["target"], "20");
    assert_eq!(references["profile"], "x86-16");
    assert_eq!(references["rows"].as_array().unwrap().len(), 1);
    assert_eq!(references["rows"][0]["kind"], "Branch");
    assert_eq!(references["rows"][0]["bytes"], json!([234, 4, 0, 1, 0]));
    assert_eq!(fs::read(&source).unwrap(), image);
}

#[test]
fn replay_moves_by_rows_without_a_window() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("rows.txt");
    let script = directory.path().join("rows.json");
    let text = format!("one\ntwo\n{}\nfour\n", "x".repeat(100));
    fs::write(&source, &text).unwrap();
    for (mode, commands, expected) in [
        ("text", json!([["navigate.text-rows", {"rows": "2"}]]), 8),
        ("text", json!([["navigate.text-rows", {"rows": "3"}]]), 109),
        (
            "text",
            json!([["navigate.text-rows", {"rows": "3"}], ["navigate.text-rows", {"rows": "-2"}]]),
            4,
        ),
        (
            "hex",
            json!([
                ["navigate.rows", {"rows": "2", "width": "16"}],
                ["navigate.row-end", {"width": "16", "phase": "0", "eof": false}]
            ]),
            47,
        ),
        (
            "hex",
            json!([
                ["navigate.rows", {"rows": "9", "width": "16"}],
                ["navigate.move", {"delta": "1"}],
                ["navigate.row-start", {"width": "16", "phase": "0"}]
            ]),
            112,
        ),
    ] {
        let mut steps = vec![json!({"id": "view.set-mode", "arguments": {"mode": mode}})];
        for step in commands.as_array().unwrap() {
            steps.push(json!({"id": step[0], "arguments": step[1]}));
        }
        let commands = json!({"schema_version": 1, "commands": steps});
        fs::write(&script, commands.to_string()).unwrap();
        let output = hiewbie()
            .arg("--replay-commands")
            .arg(&script)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["cursor"], expected.to_string(), "{commands}");
    }
}

#[test]
fn replay_refuses_more_text_rows_than_the_limit() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("rows.txt");
    let script = directory.path().join("rows.json");
    fs::write(&source, "one\ntwo\n").unwrap();
    for rows in [i64::MAX, i64::MIN, 1_000_000_000_000] {
        let commands = json!({"schema_version": 1, "commands": [
            {"id": "view.set-mode", "arguments": {"mode": "text"}},
            {"id": "navigate.text-rows", "arguments": {"rows": rows.to_string()}}
        ]});
        fs::write(&script, commands.to_string()).unwrap();
        let output = hiewbie()
            .arg("--replay-commands")
            .arg(&script)
            .arg(&source)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("Text navigation rows exceeds the configured limit of 4096"),
            "{error}"
        );
    }
}

#[test]
fn replay_turns_recorded_pages_and_checks_where_a_recording_starts() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("rows.bin");
    let script = directory.path().join("rows.json");
    let bytes: Vec<u8> = (0..0x400).map(|index| index as u8).collect();
    fs::write(&source, &bytes).unwrap();
    let replay = |script: &Path, source: &Path| {
        hiewbie()
            .arg("--replay-commands")
            .arg(script)
            .arg(source)
            .output()
            .unwrap()
    };
    let recorded = |start: &[EditCommand], commands: &[EditCommand]| {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), false);
        for command in start {
            editor.dispatch(*command).unwrap();
        }
        editor.begin_recording().unwrap();
        for command in commands {
            editor.dispatch(*command).unwrap();
        }
        fs::write(
            &script,
            serde_json::to_vec(&editor.finish_recording().unwrap()).unwrap(),
        )
        .unwrap();
    };

    // The block of the start belongs to the recording (#1478), and a page has
    // the rows of the recorded window.
    let block = EditCommand::SelectFileBlock(FileRange {
        offset: FileOffset::new(4),
        len: 4,
    });
    let page = EditCommand::MoveOnScreen {
        key: RowKey::PageDown,
        rows: 23,
        width: NonZeroU16::new(16),
        inside: 0,
    };
    recorded(
        &[
            EditCommand::SetMode(ViewMode::Hex),
            block,
            EditCommand::Goto(FileOffset::new(0x25)),
        ],
        &[page, EditCommand::BeginEdit, EditCommand::WriteByte(0xfe)],
    );
    let output = replay(&script, &source);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["cursor"], (0x25 + 23 * 16 + 1).to_string());
    assert_eq!(fs::read(&source).unwrap(), bytes);

    let shorter = directory.path().join("shorter.bin");
    fs::write(&shorter, &bytes[..0x3ff]).unwrap();
    let output = replay(&script, &shorter);
    assert!(!output.status.success());

    // An edit cannot be set up again.
    recorded(
        &[EditCommand::SetMode(ViewMode::Hex), EditCommand::BeginEdit],
        &[EditCommand::WriteByte(0xfe)],
    );
    let output = replay(&script, &source);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("started in an edit"), "{error}");
}

#[test]
fn replay_reports_checked_linear_branch_and_pointer_provenance() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("linear.exe");
    let script = directory.path().join("linear.json");
    for lx in [false, true] {
        let image = linear_images::with_local_pointer_fixups(lx);
        fs::write(&source, &image).unwrap();
        fs::write(
            &script,
            json!({
                "schema_version": 1,
                "read_only": true,
                "commands": [
                    EditCommand::SetMode(ViewMode::Code).request().unwrap(),
                    EditCommand::Goto(FileOffset::new(linear_images::ENTRY as u64)).request().unwrap(),
                    EditCommand::FollowBranch(1).request().unwrap(),
                    {"id":"analysis.reference-list","arguments":{"scope":"region"}}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let output = hiewbie()
            .arg("--replay-commands")
            .arg(&script)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let page = &report["references"];
        assert_eq!(
            report["cursor"],
            (linear_images::SECOND_PAGE + 0x40).to_string()
        );
        assert_eq!(page["state"], "complete");
        assert_eq!(
            page["rows"],
            json!([
                {"offset":linear_images::ENTRY.to_string(),"kind":"Branch","bytes":[0xff,0x25,0,0,0,0],"record":null,"instruction_mode":"x86-32"},
                {"offset":(linear_images::SECOND_PAGE + 0x30).to_string(),"kind":"Relocated pointer","bytes":[0,0,0,0],
                 "record":(linear_images::FIXUP_RECORDS + 7).to_string(),"instruction_mode":null}
            ])
        );
        assert_eq!(fs::read(&source).unwrap(), image);
    }
}

#[test]
fn replay_reports_the_split_linear_relative_operand_once() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("split.exe");
    let script = directory.path().join("split.json");
    let branch = linear_images::SECOND_PAGE - 3;
    fs::write(
        &script,
        json!({
            "schema_version": 1,
            "read_only": true,
            "commands": [
                EditCommand::SetMode(ViewMode::Code).request().unwrap(),
                EditCommand::Goto(FileOffset::new(branch as u64)).request().unwrap(),
                EditCommand::FollowBranch(1).request().unwrap(),
                {"id":"analysis.reference-list"}
            ]
        })
        .to_string(),
    )
    .unwrap();
    for lx in [false, true] {
        let image = linear_images::with_relative_fixups(lx, true);
        fs::write(&source, &image).unwrap();
        let output = hiewbie()
            .arg("--replay-commands")
            .arg(&script)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            report["cursor"],
            (linear_images::SECOND_PAGE + 0x40).to_string()
        );
        assert_eq!(report["references"]["state"], "complete");
        assert_eq!(
            report["references"]["rows"],
            json!([
                {"offset":branch.to_string(),"kind":"Branch","bytes":[0xe8,0,0,0,0],"record":null,"instruction_mode":"x86-32"},
                {"offset":(branch+1).to_string(),"kind":"Relative fixup","bytes":[0,0,0,0],
                 "record":linear_images::FIXUP_RECORDS.to_string(),"instruction_mode":null}
            ])
        );
        assert_eq!(fs::read(&source).unwrap(), image);
    }
}

#[test]
fn replay_applies_shared_commands_in_memory_only() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source.bin");
    let script = directory.path().join("script.json");
    fs::write(&source, b"ABCD").unwrap();
    let source_mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let replay = |steps: Value, read_only: bool| -> Output {
        fs::write(
            &script,
            json!({
                "schema_version": 1,
                "read_only": read_only,
                "commands": steps,
                "inspect": {"offset": 0, "length": 4}
            })
            .to_string(),
        )
        .unwrap();
        hiewbie()
            .arg("--replay-commands")
            .arg(&script)
            .arg(&source)
            .output()
            .unwrap()
    };
    let result = replay(
        json!([
            {"id":"view.set-mode","arguments":{"mode":"hex"}},
            {"id":"edit.begin"},
            {"id":"navigate.goto","arguments":{"offset":"0x1"}},
            {"id":"edit.write-byte","arguments":{"byte":254}},
            {"id":"edit.undo"},
            {"id":"edit.redo"}
        ]),
        false,
    );
    assert!(
        result.status.success(),
        "{:?}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["commands_run"], 6);
    assert_eq!(report["cursor"], "2");
    assert_eq!(report["bytes"], json!([65, 254, 67, 68]));
    assert_eq!(report["dirty"], true);

    let filled = replay(
        json!([
            {"id":"view.set-mode","arguments":{"mode":"hex"}},
            {"id":"block.select-all"},
            {"id":"block.fill","arguments":{"pattern":[127, 1]}}
        ]),
        false,
    );
    assert!(
        filled.status.success(),
        "{:?}",
        String::from_utf8_lossy(&filled.stderr)
    );
    let report: Value = serde_json::from_slice(&filled.stdout).unwrap();
    assert_eq!(report["bytes"], json!([127, 1, 127, 1]));
    assert_eq!(report["dirty"], true);

    for (steps, read_only, diagnostic) in [
        (
            json!([{"id":"edit.begin"},{"id":"file.save"}]),
            false,
            "requires a frontend",
        ),
        (json!([{"id":"edit.begin"}]), true, "read-only"),
        (
            json!([{"id":"edit.write-byte","arguments":{"byte":256}}]),
            false,
            "expected u8",
        ),
        (
            Value::Array(vec![json!({"id":"view.cycle-mode"}); 257]),
            false,
            "exceeds 256 commands",
        ),
    ] {
        let result = replay(steps, read_only);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains(diagnostic));
    }
    assert_eq!(fs::read(&source).unwrap(), b"ABCD");
    assert_eq!(
        fs::metadata(&source).unwrap().modified().unwrap(),
        source_mtime
    );
}

#[test]
fn replay_reference_list_reports_the_selected_page_and_exact_source() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("branches.bin");
    let script = directory.path().join("references.json");
    let target = 0x300u64;
    let mut image = vec![0x90; target as usize + 1];
    for at in (0..65 * 5).step_by(5) {
        image[at] = 0xe9;
        image[at + 1..at + 5].copy_from_slice(&((target as usize - at - 5) as i32).to_le_bytes());
    }
    fs::write(&source, &image).unwrap();
    fs::write(
        &script,
        json!({
            "schema_version": 1,
            "read_only": true,
            "commands": [
                {"id":"navigate.goto","arguments":{"offset":target}},
                {"id":"analysis.reference-list"},
                {"id":"analysis.reference-page","arguments":{"backward":false}},
                {"id":"navigate.reference-hit","arguments":{"index":0}}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let output = hiewbie()
        .arg("--replay-commands")
        .arg(&script)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["cursor"], "320");
    assert_eq!(report["references"]["page"], 2);
    assert_eq!(report["references"]["state"], "complete");
    let references = &report["references"];
    assert_eq!(references["scope"], "file");
    assert_eq!(references["profile"], "x86-32");
    assert_eq!(references["source_profiles"], json!(["x86-32"]));
    assert_eq!(references["decoder_backend"], "iced-x86 1.22.0");
    assert_eq!(references["endian"], "little");
    assert_eq!(
        references["instruction_starts"],
        "Decode forward from scope start"
    );
    assert_eq!(references["classes"], "Branch");
    assert_eq!(references["scan_position"], (target + 1).to_string());
    assert_eq!(references["rows"][0]["instruction_mode"], "x86-32");
    assert_eq!(report["references"]["rows"][0]["kind"], "Branch");
    assert_eq!(
        report["references"]["rows"][0]["bytes"],
        json!(&image[320..325])
    );
    assert_eq!(fs::read(&source).unwrap(), image);
}

#[test]
fn replay_reference_list_keeps_a_pointer_after_a_coincident_branch() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("overlap.bin");
    let script = directory.path().join("references.json");
    let start = 0x1700;
    let mut image = vec![0x90; start + 4];
    image[start..].copy_from_slice(&[0xe9, 0x00, 0xe9, 0x00]);
    fs::write(&source, &image).unwrap();
    fs::write(
        &script,
        json!({
            "schema_version": 1,
            "read_only": true,
            "commands": [
                {"id":"analysis.set-architecture","arguments":{"mode":"x86-16"}},
                {"id":"analysis.set-raw-base","arguments":{"address":230}},
                {"id":"navigate.goto","arguments":{"offset":3}},
                {"id":"analysis.reference-list","arguments":{"raw_pointers":true}},
                {"id":"navigate.reference-hit","arguments":{"index":1}}
            ]
        })
        .to_string(),
    )
    .unwrap();
    let output = hiewbie()
        .arg("--replay-commands")
        .arg(&script)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["cursor"], "5890");
    let page = &report["references"];
    assert_eq!(page["state"], "complete");
    assert_eq!(page["classes"], "Branch, raw pointer candidate");
    assert_eq!(
        page["rows"],
        json!([
            {"offset":"5888","kind":"Branch","bytes":[0xe9,0,0xe9],"record":null,"instruction_mode":"x86-16"},
            {"offset":"5890","kind":"Raw pointer candidate","bytes":[0xe9,0],"record":null,"instruction_mode":null}
        ])
    );
    assert_eq!(fs::read(&source).unwrap(), image);
}
