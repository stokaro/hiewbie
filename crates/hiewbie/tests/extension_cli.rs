use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use hiewbie_core::extensions::{Artifact, MAX_ARTIFACT_BYTES, MAX_MODULE_BYTES, pack};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[path = "../../../tests/fixtures/descriptor_images.rs"]
#[allow(dead_code)]
mod descriptor_images;
#[path = "../../../tests/fixtures/esp_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod esp_images;
#[path = "../../../tests/fixtures/gameboy_images.rs"]
mod gameboy_images;
#[path = "../../../tests/fixtures/gba_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod gba_images;
#[path = "support/http_server.rs"]
mod http_server;
#[path = "../../../tests/fixtures/isa_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod isa_images;
#[path = "../../../tests/fixtures/object_images.rs"]
mod object_images;
#[path = "../../../tests/fixtures/toy_machine_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod toy_machine_images;

const NOP_ID: &str = "int3-to-nop";

fn invoke(directory: &Path, arguments: &[&str]) -> Output {
    command(directory, arguments).output().unwrap()
}

fn command(directory: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hiewbie"));
    command
        .current_dir(directory)
        .env("XDG_CONFIG_HOME", directory)
        .env("XDG_STATE_HOME", directory)
        .env("APPDATA", directory)
        .env("LOCALAPPDATA", directory)
        // Nothing listens there. A server on this computer needs no proxy.
        .env("ALL_PROXY", "http://127.0.0.1:1")
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .stdin(Stdio::null())
        .args(arguments);
    command
}

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/plugins")
        .join(name)
        .join(format!("{name}.hxe"))
}

fn artifact_hash(path: &Path) -> String {
    Sha256::digest(fs::read(path).unwrap())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn repack(manifest: &str, artifact: &[u8]) -> Vec<u8> {
    let module = Artifact::parse(artifact).unwrap().module_bytes();
    pack(manifest, Some(&module)).unwrap()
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
fn decide(directory: &Path, id: &str, sha256: &str, decision: &str) {
    let directory = directory.join("hiewbie");
    fs::create_dir_all(&directory).unwrap();
    let saved = json!({
        "version": 1,
        "extensions": [{"id": id, "sha256": sha256, "decision": decision}],
    });
    fs::write(
        directory.join("extension-grants.json"),
        serde_json::to_vec(&saved).unwrap(),
    )
    .unwrap();
}

/// Copy the example that sends requests, with a server of this test in place of
/// the one that it expects on this computer.
fn known_file(directory: &Path, origin: &str) -> String {
    let bytes = fs::read(example("known-file")).unwrap();
    let artifact = Artifact::parse(&bytes).unwrap();
    let local = "http://127.0.0.1:5000";
    assert_eq!(artifact.manifest().matches(local).count(), 2);
    let path = directory.join("known-file.hxe");
    fs::write(
        &path,
        repack(&artifact.manifest().replace(local, origin), &bytes),
    )
    .unwrap();
    path.to_str().unwrap().to_owned()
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
        artifact_hash(&example("int3-runs"))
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
fn fatbin_member_uses_an_explicit_analyzer_and_child_relative_targets() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let inspect = |id: &str, analyzer: &str| {
        let parent = plugins.join("fatbin/fatbin.hxe");
        let child = plugins.join(format!("{analyzer}/{analyzer}.hxe"));
        invoke(
            root,
            &[
                "--json",
                "--run-extension",
                parent.to_str().unwrap(),
                "--extension-argument",
                &format!("member={id}"),
                "--extension-child",
                child.to_str().unwrap(),
                "host.bin",
            ],
        )
    };
    let host = include_bytes!("../../../tests/fixtures/gpu/cuda-host.elf");
    fs::write(root.join("host.bin"), host).unwrap();
    for (id, offset) in [("208", 0x248), ("CB0", 0xcf0)] {
        let result = report(&inspect(id, "cubin"));
        assert_eq!(
            result["member"],
            json!({
                "source": {"offset":offset.to_string(),"length":"1114"},
                "offsets":"logical", "read_only":true,
            })
        );
        assert_eq!(
            result["input"],
            json!({"kind":"document","offset":"0","length":"5392"})
        );
        let rows = result["view"].as_array().unwrap();
        let fill = rows
            .iter()
            .find(|row| row["text"].as_str().unwrap().contains("Kernel  fill"))
            .unwrap();
        assert_eq!(fill["target"]["offset"], "2432");
    }
    assert!(!inspect("0", "cubin").status.success());
    assert!(!inspect("ABC", "cubin").status.success());
    for args in [
        vec!["--extension-child", "child.hxe", "host.bin"],
        vec![
            "--run-extension",
            "parent.hxe",
            "--extension-child",
            "child.hxe",
            "--extension-output",
            "copy.bin",
            "host.bin",
        ],
    ] {
        let error = invoke(root, &args);
        assert!(!error.status.success());
        assert!(String::from_utf8_lossy(&error.stderr).contains("--extension-child"));
        assert!(!root.join("copy.bin").exists());
    }
    assert_eq!(fs::read(root.join("host.bin")).unwrap(), host);
    fs::write(
        root.join("host.bin"),
        include_bytes!("../../../tests/fixtures/gpu/nv-none.fatbin"),
    )
    .unwrap();
    let result = report(&inspect("10", "ptx"));
    assert_eq!(
        result["member"],
        json!({
            "source": {"offset":"96","length":"694"}, "offsets":"slice","read_only":true,
        })
    );
    assert!(
        result["view"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["text"].as_str().unwrap().contains("fill"))
    );
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn fatbin_navigation_uses_record_ids_even_for_duplicate_names_and_targets() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let host = include_bytes!("../../../tests/fixtures/gpu/cuda-host.elf");
    let plain = include_bytes!("../../../tests/fixtures/gpu/nv-none.fatbin");
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/fatbin/fatbin.hxe");
    let run = |options: &[&str]| {
        let mut args = vec!["--json", "--run-extension", module.to_str().unwrap()];
        args.extend_from_slice(options);
        args.push("image.bin");
        report(&invoke(root, &args))
    };
    fs::write(root.join("image.bin"), host).unwrap();
    let list = run(&[]);
    let rows = list["view"].as_array().unwrap();
    for (id, offset) in [("208", 0x248), ("CB0", 0xcf0)] {
        let row = rows
            .iter()
            .find(|row| {
                row["text"]
                    .as_str()
                    .unwrap()
                    .starts_with(&format!("ID {id} "))
            })
            .unwrap();
        assert_eq!(
            row["target"],
            json!({"offset":offset.to_string(),"length":"1114"})
        );
        let out = format!("copy-{id}");
        let result = run(&[
            "--extension-argument",
            &format!("member={id}"),
            "--extension-output",
            &out,
        ]);
        assert_eq!(result["output"]["written"], true);
        assert_eq!(result["view"][0]["target"], row["target"]);
        assert_eq!(
            fs::read(root.join(out)).unwrap(),
            &plain[0x358..0x358 + 5392]
        );
    }
    assert!(run(&["--extension-argument", "member=ABC"])["output"].is_null());
    assert_eq!(fs::read(root.join("image.bin")).unwrap(), host);
    let mut damaged = host.to_vec();
    damaged[0x248] = 0;
    fs::write(root.join("image.bin"), damaged).unwrap();
    assert!(run(&["--extension-argument", "member=208"])["output"].is_null());
    assert_eq!(
        run(&["--extension-argument", "member=CB0"])["output"]["length"],
        5392
    );
}

#[test]
fn cubin_navigation_reports_file_backed_ranges_only_for_verified_cuda() {
    let directory = tempfile::tempdir().unwrap();
    let mut bytes = include_bytes!("../../../tests/fixtures/gpu/sample.cubin").to_vec();
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/cubin/cubin.hxe");
    let run = |input: &[u8]| {
        fs::write(directory.path().join("image.bin"), input).unwrap();
        report(&invoke(
            directory.path(),
            &[
                "--json",
                "--run-extension",
                module.to_str().unwrap(),
                "image.bin",
            ],
        ))
    };
    let result = run(&bytes);
    let rows = result["view"].as_array().unwrap();
    assert!(rows[1]["text"].as_str().unwrap().starts_with("sm_90 "));
    for (label, start, len, action) in [
        ("Kernel  clear", 0xb00, 256, "view.code-or-hex"),
        ("Device function  twice", 0xc00, 256, "view.code-or-hex"),
        ("Kernel  fill", 0xd00, 384, "view.code-or-hex"),
        ("Symbol 20", 0x5b8, 24, "view.set-mode=hex"),
        (".nv.info.fill  96", 0x8e0, 96, "view.set-mode=hex"),
        (".rela.text.fill[0]", 0x970, 24, "view.set-mode=hex"),
    ] {
        let row = rows
            .iter()
            .find(|r| r["text"].as_str().unwrap().contains(label))
            .unwrap();
        assert_eq!(
            row["target"],
            json!({"offset": start.to_string(), "length": len.to_string()})
        );
        assert_eq!(row["command"], action);
    }
    bytes[48] = 0xff;
    assert!(run(&bytes).to_string().contains("Unverified CUDA target"));
    bytes[18] = 62;
    let cpu = run(&bytes);
    assert!(cpu["view"][0]["target"].is_null());
    assert!(!cpu.to_string().contains("Kernel"));
}

#[test]
fn ptx_navigation_reports_byte_ranges_in_an_extracted_payload() {
    let directory = tempfile::tempdir().unwrap();
    let source =
        include_str!("../../../tests/fixtures/gpu/source.ptx").replace('\n', "\r\n") + "\0";
    let module = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/ptx/ptx.hxe");
    let run = |bytes: &str| {
        fs::write(directory.path().join("member.bin"), bytes.as_bytes()).unwrap();
        report(&invoke(
            directory.path(),
            &[
                "--json",
                "--run-extension",
                module.to_str().unwrap(),
                "member.bin",
            ],
        ))
    };
    let result = run(&source);
    let rows = result["view"].as_array().unwrap();
    for (line, start, len) in [
        (1, source.find("helper").unwrap(), 6),
        (4, source.find("pending").unwrap(), 7),
        (5, source.find("fill").unwrap(), 4),
        (7, source.find("done:").unwrap(), 4),
        (10, source.rfind("done:").unwrap(), 4),
    ] {
        assert_eq!(
            rows[line]["target"],
            json!({"offset": start.to_string(), "length": len.to_string()})
        );
        assert_eq!(rows[line]["command"], "view.set-mode=hex");
    }
    assert!(!result.to_string().contains("phantom"));
    let truncated = run(".version 8.0 .target sm_90 .entry bad(");
    assert!(
        truncated["view"][1]["text"]
            .as_str()
            .unwrap()
            .contains("Missing )")
    );
    assert!(run(".version 8.0 .entry fake() {}")["view"][0]["target"].is_null());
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
            "length_change": "0",
            "approval": "required",
            "copied": false,
        })
    );
    assert!(refusal(&invoke(root, &copy)).contains("approval required"));

    // A decision belongs to one module and never to a changed one.
    decide(root, NOP_ID, &"0".repeat(64), "allow");
    assert!(refusal(&invoke(root, &copy)).contains("approval required"));
    let sha256 = artifact_hash(&example("int3-to-nop"));
    decide(root, NOP_ID, &sha256, "deny");
    assert!(refusal(&invoke(root, &copy)).contains("edit denied"));
    assert!(!root.join("out.bin").exists());

    decide(root, NOP_ID, &sha256, "allow");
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
fn a_copy_of_a_resized_file_has_the_new_length() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("in.bin"), b"<4d 5a 90>tail").unwrap();
    let manifest = example("hex-to-bytes");
    let request = [
        "--run-extension",
        manifest.to_str().unwrap(),
        "--extension-block",
        "1:9",
        "in.bin",
    ];
    let json = report(&invoke(root, &[&request[..], &["--json"]].concat()));
    assert_eq!(
        json["proposed_edit"],
        json!({
            "offset": "1",
            "length": "8",
            "changed_bytes": 8,
            "changed_ranges": 1,
            "length_change": "-5",
            "approval": "required",
            "copied": false,
        })
    );
    let sha256 = artifact_hash(&example("hex-to-bytes"));
    decide(root, "hex-to-bytes", &sha256, "allow");
    let copied = invoke(
        root,
        &[&request[..], &["--extension-copy", "out.bin"]].concat(),
    );
    assert!(copied.status.success(), "{copied:?}");
    let text = String::from_utf8(copied.stdout).unwrap();
    for expected in [
        "-8 +3 bytes in 1 range, 00000001-00000008",
        "The file gets 5 bytes shorter; what follows moves",
    ] {
        assert!(text.contains(expected), "{expected} missing in {text}");
    }
    assert_eq!(
        fs::read(root.join("out.bin")).unwrap(),
        b"<\x4d\x5a\x90>tail"
    );
    assert_eq!(fs::read(root.join("in.bin")).unwrap(), b"<4d 5a 90>tail");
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

    // A corrupt .hxe never reaches execution.
    let mut artifact = fs::read(example("int3-runs")).unwrap();
    artifact[0] ^= 1;
    fs::write(root.join("int3-runs.hxe"), artifact).unwrap();
    let changed = invoke(root, &["--run-extension", "int3-runs.hxe", "in.bin"]);
    assert!(!changed.status.success(), "{changed:?}");
    assert!(changed.stdout.is_empty());

    // Data-only artifacts are valid extensions but have no executable CLI entry.
    for (kind, lines) in [
        ("operation", "operation=invert-block"),
        ("key-map", "map=a b"),
    ] {
        let manifest = format!("hiewbie-extension 4\nkind={kind}\nid=one\nname=One\n{lines}\n");
        fs::write(root.join("data.hxe"), pack(&manifest, None).unwrap()).unwrap();
        let data = invoke(root, &["--run-extension", "data.hxe", "in.bin"]);
        assert!(refusal(&data).contains("contains data only"), "{data:?}");
    }
}

/// A module that loads 16 bytes of its private data, sets the first one to 7,
/// and stores 4 bytes:
///
/// ```wat
/// (drop (call $load (i32.const 32768) (i32.const 16)))
/// (i32.store8 (i32.const 32768) (i32.const 7))
/// (call $store (i32.const 32768) (i32.const 4))
/// ```
const STORING_MODULE: &str = "0061736d010000000123076000017f60017f017f60000060027f7f017f\
6000017e60037e7f7f017f60027f7f000220020768696577626965046c6f6164000307686965776269650573746f7265\
000603050400010100050401010102074b05066d656d6f727902000b686965776269655f61626900020d686965776269\
655f696e70757400030f686965776269655f616e616c797a6500040e686965776269655f6f757470757400050a310404\
0041010b0600418080020b1e0041808002411010001a4180800241073a0000418080024104100141000b040041000b";

#[test]
fn private_data_is_shared_with_the_editor() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let data = root.join("hiewbie").join("extensions");
    let module: Vec<u8> = (0..STORING_MODULE.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&STORING_MODULE[at..at + 2], 16).unwrap())
        .collect();
    let manifest = "hiewbie-extension 4\nkind=plugin\nid=storing\nname=Storing\nversion=1\n\
         input=window\nstorage=private\n";
    fs::write(
        root.join("storing.hxe"),
        pack(manifest, Some(&module)).unwrap(),
    )
    .unwrap();
    fs::write(root.join("a.bin"), [0; 4]).unwrap();
    let run = || invoke(root, &["--run-extension", "storing.hxe", "a.bin"]);

    assert!(run().status.success());
    let file = data.join("extension-storing.data");
    assert_eq!(fs::read(&file).unwrap(), [7, 0, 0, 0]);
    fs::write(&file, b"abcdef").unwrap();
    assert!(run().status.success());
    assert_eq!(fs::read(&file).unwrap(), b"\x07bcd");

    // Data that cannot be read stops the run instead of starting over.
    fs::write(&file, vec![0; 64 * 1024 + 1]).unwrap();
    let error = refusal(&run());
    assert!(error.contains("Private data"), "{error}");
    assert_eq!(fs::metadata(&file).unwrap().len(), 64 * 1024 + 1);

    // What the editor stored applies here: the DOS header stays folded.
    let mut headers = vec![0; 0x100];
    headers[..2].copy_from_slice(b"MZ");
    fs::write(root.join("a.exe"), headers).unwrap();
    fs::write(data.join("extension-mz-header.data"), [1, 1]).unwrap();
    let manifest = example("mz-header");
    let json = report(&invoke(
        root,
        &[
            "--json",
            "--run-extension",
            manifest.to_str().unwrap(),
            "a.exe",
        ],
    ));
    assert_eq!(json["view"][0]["text"], "+ DOS header", "{json}");
}

#[test]
fn derived_output_is_written_only_to_the_named_new_file() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("data.bin"), [0xde, 0xad, 0xbe, 0xef]).unwrap();
    let manifest = example("copy-as-c");
    let run = |extra: &[&str]| {
        let arguments = [
            "--run-extension",
            manifest.to_str().unwrap(),
            "--extension-block",
            "1:3",
            "data.bin",
        ];
        invoke(root, &[&arguments[..], extra].concat())
    };

    let text = run(&[]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("Message: 2 bytes as a C array"), "{text}");
    assert!(
        text.contains("Output: 96 bytes (text); not saved, --extension-output names a file"),
        "{text}"
    );
    assert_eq!(
        report(&run(&["--json"]))["output"],
        json!({"kind": "text", "length": 96, "written": false})
    );

    let saved = report(&run(&["--json", "--extension-output", "data.h"]));
    assert_eq!(saved["output"]["written"], true);
    let header = fs::read_to_string(root.join("data.h")).unwrap();
    assert!(header.ends_with("    0xad, 0xbe,\n};\n"), "{header}");

    // An existing file and the input stay as they are.
    for path in ["data.h", "data.bin"] {
        let before = fs::read(root.join(path)).unwrap();
        let error = refusal(&run(&["--extension-output", path]));
        assert!(
            error.contains("cannot write the extension output"),
            "{error}"
        );
        assert_eq!(fs::read(root.join(path)).unwrap(), before);
    }

    // Unless the user asks for the end of the file, which can also be a new one.
    for (path, content) in [("data.h", header.repeat(2)), ("new.h", header.clone())] {
        let added = run(&["--extension-append", path]);
        assert!(added.status.success(), "{added:?}");
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), content);
    }
    let error = refusal(&run(&["--extension-append", "data.bin"]));
    assert!(error.contains("the open document"), "{error}");
    // Another name for the open document does not help, and a link is not followed.
    fs::hard_link(root.join("data.bin"), root.join("alias.bin")).unwrap();
    let error = refusal(&run(&["--extension-append", "alias.bin"]));
    assert!(error.contains("the open document"), "{error}");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("data.h"), root.join("link.h")).unwrap();
        for option in ["--extension-append", "--extension-output"] {
            refusal(&run(&[option, "link.h"]));
        }
    }
    assert_eq!(
        fs::read(root.join("data.bin")).unwrap(),
        [0xde, 0xad, 0xbe, 0xef]
    );
    assert_eq!(
        fs::read_to_string(root.join("data.h")).unwrap(),
        header.repeat(2)
    );
    let both = ["--extension-append", "a.h", "--extension-output", "b.h"];
    assert!(refusal(&run(&both)).contains("only once"));

    let runs = example("int3-runs");
    let arguments = ["--run-extension", runs.to_str().unwrap(), "data.bin"];
    let extra = ["--extension-output", "runs.txt"];
    let error = refusal(&invoke(root, &[&arguments[..], &extra].concat()));
    assert!(error.contains("declares output=text"), "{error}");
    assert!(!root.join("runs.txt").exists());
    let error = refusal(&invoke(root, &["--extension-output", "x.txt", "data.bin"]));
    assert!(error.contains("require --run-extension"), "{error}");
}

#[test]
fn values_come_from_the_command_line_or_the_manifest() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut bytes = vec![0; 32];
    bytes[8..12].copy_from_slice(&0x40_1000_u32.to_le_bytes());
    bytes[16..20].copy_from_slice(&0x50_0000_u32.to_le_bytes());
    fs::write(root.join("data.bin"), bytes).unwrap();
    let manifest = example("dwords-in-range");
    let run = |extra: &[&str]| {
        let arguments = ["--run-extension", manifest.to_str().unwrap(), "data.bin"];
        invoke(root, &[&arguments[..], extra].concat())
    };
    let offsets = |extra: &[&str]| -> Vec<String> {
        report(&run(&[&["--json"], extra].concat()))["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|finding| finding["offset"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(offsets(&[]), ["8"]);
    assert_eq!(
        offsets(&["--extension-argument", "high=500000"]),
        ["8", "16"]
    );
    assert_eq!(
        offsets(&[
            "--extension-argument",
            "low=5242880t",
            "--extension-argument",
            "high=500000"
        ]),
        ["16"]
    );

    for (arguments, message) in [
        (
            &["--extension-argument", "high=much"][..],
            "Highest value: enter hex, or decimal with t; \
             give it with --extension-argument high=VALUE",
        ),
        (
            &["--extension-argument", "other=1"],
            "no argument named other",
        ),
        (&["--extension-argument", "high"], "requires ID=VALUE"),
        (
            &[
                "--extension-argument",
                "low=1",
                "--extension-argument",
                "low=2",
            ],
            "low may be supplied only once",
        ),
    ] {
        let error = refusal(&run(arguments));
        assert!(error.contains(message), "{error}");
    }
    let error = refusal(&invoke(root, &["--extension-argument", "a=1", "data.bin"]));
    assert!(error.contains("require --run-extension"), "{error}");
}

#[test]
fn names_come_from_the_sidecar_of_this_revision() {
    use hiewbie::file::{FileSource, annotations};
    use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};
    use hiewbie_core::{Command, Document, Editor, FileOffset, ViewMode};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let path = root.join("data.bin");
    fs::write(&path, [0x90; 32]).unwrap();
    let manifest = example("names-to-header");
    let run = || {
        let arguments = ["--run-extension", manifest.to_str().unwrap(), "data.bin"];
        invoke(root, &arguments)
    };
    let message = |text: &str| {
        let output = run();
        assert!(output.status.success(), "{output:?}");
        let report = String::from_utf8(output.stdout).unwrap();
        assert!(report.contains(text), "{report}");
    };
    message("The file has no names");

    let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), false);
    for command in [
        Command::SetMode(ViewMode::Hex),
        Command::Goto(FileOffset::new(16)),
        Command::SetAnnotationText {
            kind: TextAnnotation::Name,
            domain: AnnotationDomain::File,
            text: AnnotationText::new("table").unwrap(),
            id: None,
        },
    ] {
        editor.dispatch(command).unwrap();
    }
    let source = editor.document().source();
    annotations::save(
        source,
        &annotations::SidecarStamp::default(),
        annotations::Revision::capture(source, &|| false).unwrap(),
        &annotations::Metadata {
            annotations: editor.annotations().clone(),
            bookmarks: None,
            text_profile: None,
            names_file: None,
        },
    )
    .unwrap();
    message("1 name as a C header");

    // Another file content would put the names on the wrong bytes.
    fs::write(&path, [0x91; 32]).unwrap();
    let error = refusal(&run());
    assert!(error.contains("another revision of the file"), "{error}");
    fs::write(annotations::sidecar_path(&path), b"{").unwrap();
    let error = refusal(&run());
    assert!(
        error.contains("cannot read the annotation sidecar"),
        "{error}"
    );
}

#[test]
fn a_file_for_an_extension_is_named_on_the_command_line() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("data.bin"), b"\x90\x55\x8b\xec").unwrap();
    fs::write(root.join("patterns.txt"), "frame: 55 8B EC\n").unwrap();
    let manifest = example("pattern-list");
    let run = |extra: &[&str]| {
        let arguments = ["--run-extension", manifest.to_str().unwrap(), "data.bin"];
        invoke(root, &[&arguments[..], extra].concat())
    };
    let found = report(&run(&[
        "--json",
        "--extension-argument",
        "patterns=patterns.txt",
    ]));
    assert_eq!(found["findings"][0]["offset"], "1");
    assert_eq!(found["findings"][0]["label"], "frame");

    let error = refusal(&run(&[]));
    assert!(
        error.contains("Pattern file: choose a file; give it with --extension-argument patterns="),
        "{error}"
    );
    // The last line of a file with the highest size there is.
    let mut list = "# comment\n".repeat(1024 * 1024 / 10 - 1);
    list.push_str("last: 8B EC\n");
    list.insert_str(0, &"#".repeat(1024 * 1024 - list.len()));
    fs::write(root.join("long.txt"), &list).unwrap();
    let found = report(&run(&[
        "--json",
        "--extension-argument",
        "patterns=long.txt",
    ]));
    assert_eq!(found["findings"][0]["label"], "last");
    fs::write(root.join("long.txt"), list + "\n").unwrap();
    for path in ["missing.txt", ".", "long.txt"] {
        let error = refusal(&run(&["--extension-argument", &format!("patterns={path}")]));
        assert!(error.contains("Pattern file: "), "{error}");
    }
}

#[test]
fn a_contributed_decoder_reads_the_file_that_it_needs() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/microcode");
    let module = plugin.join("microcode.hxe");
    let module = module.to_str().unwrap();
    // A header of five bytes in front of the words.
    let words = fs::read(plugin.join("profiles/intel-8086.bin")).unwrap();
    fs::write(root.join("rom.bin"), [&[0xee; 5], &words[..]].concat()).unwrap();
    let decode = |options: &[&str]| {
        let mut arguments = vec!["--run-extension", module, "--contribution", "decoder"];
        arguments.extend(options);
        arguments.push("rom.bin");
        invoke(root, &arguments)
    };
    let argument = |name: &str| {
        let path = plugin.join("profiles").join(name);
        format!("profile={}", path.to_str().unwrap())
    };
    let intel = argument("intel-8086.ucode.json");

    // Record 0 is at the first row.
    let options = ["--extension-argument", &intel, "--offset", "5", "--count"];
    let found = report(&decode(&[&options[..], &["1000", "--json"]].concat()));
    assert_eq!(found["configuration"]["title"], "Intel 8086", "{found}");
    assert_eq!(found["configuration"]["record_bytes"], 3);
    assert_eq!(found["end"], "file");
    let rows = found["instructions"].as_array().unwrap();
    let vectors = fs::read_to_string(plugin.join("vectors/intel-8086.tsv")).unwrap();
    let expected: Vec<_> = vectors
        .lines()
        .filter(|row| !row.starts_with('#'))
        .collect();
    assert_eq!(rows.len(), expected.len());
    for (index, (row, expected)) in rows.iter().zip(expected).enumerate() {
        let (_, text) = expected.split_once('\t').unwrap();
        assert_eq!(row["offset"], (5 + index * 3).to_string(), "{row}");
        let text = text.strip_prefix("#UNK ; ").unwrap_or(text);
        assert_eq!(row["text"], text, "{row}");
    }
    let printed = decode(&[&options[..], &["1"]].concat());
    let printed = String::from_utf8(printed.stdout).unwrap();
    assert!(
        printed.contains("Profile: Intel 8086, 3 bytes in a record\n"),
        "{printed}"
    );
    assert!(
        printed.contains("  789016  SIGMA -> tmpB | CY 8\n"),
        "{printed}"
    );

    let wrong = argument("intel-8086.bin");
    let missing = argument("missing.json");
    let large = root.join("large.json");
    fs::write(&large, " ".repeat(70_000)).unwrap();
    let large = format!("profile={}", large.to_str().unwrap());
    for (options, reason) in [
        (
            &[][..],
            "the decoder microcode.microcode needs a file: Microcode profile; \
             give it with --extension-argument profile=FILE",
        ),
        (
            &["--extension-argument", &wrong][..],
            "the decoder microcode.microcode does not take the file: \
             Invalid JSON: it is not UTF-8",
        ),
        (
            &["--extension-argument", &missing][..],
            "Microcode profile: ",
        ),
        (
            &["--extension-argument", &large][..],
            "Microcode profile: the file has more than 60 KiB",
        ),
        (
            &[
                "--extension-argument",
                &intel,
                "--extension-argument",
                "page=2",
            ][..],
            "the decoder microcode.microcode does not read the argument page",
        ),
    ] {
        let error = refusal(&decode(options));
        assert!(error.contains(reason), "{error}");
    }
    // A decoder without a file has no argument.
    let chip8 = example("chip8-decoder");
    let error = refusal(&invoke(
        root,
        &[
            "--run-extension",
            chip8.to_str().unwrap(),
            "--contribution",
            "decoder",
            "--extension-argument",
            "profile=x",
            "rom.bin",
        ],
    ));
    assert!(
        error.contains("the decoder chip8-decoder.chip8 does not read the argument profile"),
        "{error}"
    );
}

#[test]
fn a_profile_file_selects_the_microcode_of_a_listing() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/microcode");
    let run = |module: &str, profile: &Path, words: &Path| {
        let profile = format!("profile={}", profile.to_str().unwrap());
        let arguments = ["--run-extension", module, "--extension-argument", &profile];
        invoke(
            root,
            &[&arguments[..], &["--json", words.to_str().unwrap()]].concat(),
        )
    };
    let module = plugin.join("microcode.hxe");
    let module = module.to_str().unwrap();
    for name in ["demo-transfer", "intel-8086"] {
        let profile = plugin.join(format!("profiles/{name}.ucode.json"));
        let words = plugin.join(format!("profiles/{name}.bin"));
        let found = report(&run(module, &profile, &words));
        let rows: Vec<_> = found["view"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| !row["target"].is_null())
            .collect();
        let vectors = fs::read_to_string(plugin.join(format!("vectors/{name}.tsv"))).unwrap();
        let expected: Vec<_> = vectors
            .lines()
            .filter(|row| !row.starts_with('#'))
            .collect();
        assert_eq!(rows.len(), expected.len());
        let mut offset = 0;
        for (row, expected) in rows.iter().zip(expected) {
            let (bytes, text) = expected.split_once('\t').unwrap();
            let length = bytes.split(' ').count();
            assert_eq!(row["target"]["offset"], offset.to_string(), "{row}");
            assert_eq!(row["target"]["length"], length.to_string(), "{row}");
            assert!(row["text"].as_str().unwrap().ends_with(text), "{row}");
            offset += length;
        }
    }

    // The output has the first page and says so.
    let demo = plugin.join("profiles/demo-transfer.ucode.json");
    fs::write(root.join("long.bin"), [0xa6; 300]).unwrap();
    let found = report(&run(module, &demo, &root.join("long.bin")));
    assert_eq!(found["message"], "Records 0 to 255 of 300, page 1 of 2");

    fs::write(root.join("empty.bin"), []).unwrap();
    let error = refusal(&run(module, &demo, &root.join("empty.bin")));
    assert!(error.contains("The file is empty"), "{error}");
    let wrong = fs::read_to_string(&demo).unwrap().replace("0xf0", "0x1f0");
    fs::write(root.join("wrong.ucode.json"), wrong).unwrap();
    let error = refusal(&run(
        module,
        &root.join("wrong.ucode.json"),
        &root.join("long.bin"),
    ));
    assert!(
        error.contains("$.rules[0].mask: 0x1f0 has more than 8 bits"),
        "{error}"
    );
}

#[test]
fn an_artifact_can_be_larger_than_one_read_but_stays_bounded() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("data.bin"), [0xcc; 8]).unwrap();
    let original = fs::read(example("int3-runs")).unwrap();
    let metadata_bytes = original.len() - Artifact::parse(&original).unwrap().module_bytes().len();
    let module_boundary = MAX_MODULE_BYTES + metadata_bytes;
    let run = |size: usize| {
        // A custom section with an empty name fills the artifact to this size.
        let mut bytes = original.clone();
        let len = size - bytes.len() - 4;
        bytes.extend([
            0,
            len as u8 | 0x80,
            (len >> 7) as u8 | 0x80,
            (len >> 14) as u8,
        ]);
        bytes.resize(size, 0);
        fs::write(root.join("large.hxe"), bytes).unwrap();
        invoke(
            root,
            &["--run-extension", "large.hxe", "--json", "data.bin"],
        )
    };
    for size in [64 * 1024 + 1, module_boundary] {
        let found = report(&run(size));
        assert_eq!(found["findings"][0]["label"], "int3 padding");
    }
    let error = refusal(&run(module_boundary + 1));
    assert!(error.contains("extension module"), "{error}");
    let error = refusal(&run(MAX_ARTIFACT_BYTES + 1));
    assert!(error.contains("Extension files are limited"), "{error}");
}

#[test]
fn a_large_file_for_an_extension_has_a_limit_of_its_own() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let size = 70_000;
    fs::write(root.join("data.bin"), vec![0; size]).unwrap();
    // More than the memory of a module.
    let mut other = vec![0; 17 * 1024 * 1024];
    other[size - 1] = 0xc3;
    fs::write(root.join("other.bin"), &other).unwrap();
    fs::File::create(root.join("huge.bin"))
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    let manifest = example("file-diff");
    let run = |other: &str| {
        let manifest = manifest.to_str().unwrap();
        let other = format!("other={other}");
        invoke(
            root,
            &[
                "--run-extension",
                manifest,
                "--json",
                "--extension-argument",
                &other,
                "data.bin",
            ],
        )
    };
    let found = report(&run("other.bin"));
    assert_eq!(
        found["message"],
        "1 difference; the other file has 17755792 more bytes"
    );
    assert_eq!(found["findings"][0]["offset"], (size - 1).to_string());
    assert_eq!(found["findings"][0]["label"], "other: C3");

    let error = refusal(&run("huge.bin"));
    assert!(
        error.contains("Other file: the file has more than 64 MiB"),
        "{error}"
    );
}

#[test]
fn a_service_is_named_on_the_command_line() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("data.bin"), b"\0aHR0cDovL2V4YW1wbGUuY29tLw==\0").unwrap();
    let (client, provider) = (example("base64-text"), example("base64-decoder"));
    let client = client.to_str().unwrap();
    let provider = provider.to_str().unwrap();
    let run = |manifest: &str, extra: &[&str]| {
        invoke(
            root,
            &[&["--run-extension", manifest, "data.bin"], extra].concat(),
        )
    };
    let found = report(&run(client, &["--json", "--extension-service", provider]));
    assert_eq!(found["findings"][0]["offset"], "1");
    assert_eq!(found["findings"][0]["label"], "http://example.com/");

    let error = refusal(&run(client, &[]));
    assert!(
        error.contains("provides base64 1; give its .hxe file with --extension-service"),
        "{error}"
    );
    let error = refusal(&run(client, &["--extension-service", client]));
    assert!(error.contains("a provides= declaration"), "{error}");
    let error = refusal(&run(provider, &[]));
    assert!(error.contains("only works for other"), "{error}");
    let error = refusal(&invoke(
        root,
        &["--extension-service", provider, "data.bin"],
    ));
    assert!(error.contains("require --run-extension"), "{error}");
}

/// The release guests run this script with the packaged editor. Here it keeps
/// the expected report current.
#[cfg(unix)]
#[test]
fn the_check_for_release_guests_accepts_the_examples() {
    let build = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build");
    let directory = tempfile::tempdir().unwrap();
    let mut identities = Vec::new();
    for entry in fs::read_dir(build.join("../examples/plugins")).unwrap() {
        let entry = entry.unwrap().path();
        for file in entry
            .is_dir()
            .then(|| fs::read_dir(entry).unwrap())
            .into_iter()
            .flatten()
        {
            let file = file.unwrap();
            let name = file.file_name().into_string().unwrap();
            if let Some(id) = name.strip_suffix(".hxe") {
                identities.push(format!("Extension {id} {}", artifact_hash(&file.path())));
                fs::copy(file.path(), directory.path().join(name)).unwrap();
            }
        }
    }
    let output = Command::new("sh")
        .arg(build.join("extension-check.sh"))
        .arg(env!("CARGO_BIN_EXE_hiewbie"))
        .arg(directory.path())
        .arg(build.join("extension-check.txt"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut reported: Vec<_> = said.lines().collect();
    let count = format!("HIEWBIE_EXTENSIONS={}", identities.len());
    assert_eq!(reported.pop(), Some(count.as_str()));
    identities.sort_unstable();
    reported.sort_unstable();
    assert_eq!(reported, identities);
}

#[test]
fn a_request_needs_a_decision_about_its_server() {
    let server = http_server::serve(vec![
        http_server::answer(
            "200 OK",
            br#"{"FileName": "bin/\"true\"", "FileSize": "3", "source": "test"}"#,
        ),
        http_server::answer("404 Not Found", b"{}"),
        b"HTTP/1.1 307 Moved\r\nLocation: https://elsewhere.example/\r\n\r\n".to_vec(),
        http_server::answer("500 Broken", b""),
    ]);
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("abc.bin"), b"abc").unwrap();
    let manifest = known_file(root, &server.origin);
    let choice = format!("server={}", server.origin);
    let arguments = [
        "--run-extension",
        &manifest,
        "--extension-argument",
        &choice,
        "abc.bin",
    ];
    let asking = |more: &[&str]| invoke(root, &[&arguments[..], more].concat());

    // Nobody can be asked here, so nothing is sent.
    let output = asking(&["--json"]);
    let json = report(&output);
    assert_eq!(json["message"], "The server was not asked");
    let problem = json["problem"].as_str().unwrap();
    assert!(problem.contains("--extension-allow"), "{problem}");
    assert!(problem.contains(&server.origin), "{problem}");
    assert!(server.requests.try_recv().is_err());

    // SHA-256 of "abc", from FIPS 180-4.
    let digest = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
    let allow = ["--extension-allow", &server.origin, "--json"];
    let json = report(&asking(&allow));
    assert_eq!(json["message"], "The server knows this file");
    assert_eq!(json["problem"], Value::Null);
    let rows: Vec<_> = json["view"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            &format!("SHA-256  {}", &digest[..32]),
            &format!("         {}", &digest[32..]),
            r#"Name       bin/\"true\""#,
            "Size       3",
            "Source     test",
        ]
    );
    let request = server.requests.recv().unwrap();
    assert!(
        request.starts_with(&format!("GET /lookup/sha256/{digest} HTTP/1.1\r\n")),
        "{request}"
    );

    // A saved decision allows it too.
    let sha256 = artifact_hash(Path::new(&manifest));
    let grants = root.join("hiewbie");
    let save = |decision: &str| {
        fs::create_dir_all(&grants).unwrap();
        let saved = json!({"version": 1, "extensions": [{
            "id": "known-file", "sha256": sha256, "origin": server.origin, "decision": decision,
        }]});
        let path = grants.join("extension-grants.json");
        fs::write(path, serde_json::to_vec(&saved).unwrap()).unwrap();
    };
    save("allow");
    let text = String::from_utf8(asking(&[]).stdout).unwrap();
    assert!(
        text.contains("Message: The server does not know this file"),
        "{text}"
    );
    // A server cannot send the request on to one that the manifest does not name.
    let text = String::from_utf8(asking(&[]).stdout).unwrap();
    assert!(
        text.contains("Message: The server did not answer"),
        "{text}"
    );
    assert!(
        text.contains("redirects to https://elsewhere.example/"),
        "{text}"
    );
    save("deny");
    let json = report(&asking(&["--json"]));
    assert_eq!(json["message"], "The server was not asked");
    // The option counts more than a saved decision.
    let json = report(&asking(&allow));
    assert_eq!(json["message"], "The server answered with status 500");
    assert_eq!(server.requests.iter().take(3).count(), 3);

    let other = refusal(&asking(&["--extension-allow", "https://other.example"]));
    assert!(
        other.contains("needs a server or a program of the manifest"),
        "{other}"
    );
    assert!(
        other.contains("https://hashlookup.circl.lu, http"),
        "{other}"
    );
    let none = refusal(&invoke(
        root,
        &[
            "--run-extension",
            example("int3-runs").to_str().unwrap(),
            "--extension-allow",
            &server.origin,
            "abc.bin",
        ],
    ));
    assert!(none.contains("names none"), "{none}");
}

#[test]
fn a_program_needs_a_decision_too() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("words.txt"), "two\none\n").unwrap();
    let bytes = fs::read(example("file-type")).unwrap();
    let artifact = Artifact::parse(&bytes).unwrap();
    let brief = "program=file --brief {document}";
    assert_eq!(artifact.manifest().matches(brief).count(), 1);
    // Every system has this one.
    let text = artifact
        .manifest()
        .replace(brief, "program=sort {document}");
    let manifest = root.join("file-type.hxe");
    fs::write(&manifest, repack(&text, &bytes)).unwrap();
    let manifest = manifest.to_str().unwrap();
    let running = |more: &[&str]| {
        let arguments = ["--run-extension", manifest, "words.txt"];
        invoke(root, &[&arguments[..], more].concat())
    };

    let json = report(&running(&["--json"]));
    assert_eq!(json["message"], "file was not run");
    let problem = json["problem"].as_str().unwrap();
    assert!(problem.starts_with("sort did not run: allow it with --extension-allow"));

    let rows = |json: &Value| -> Vec<String> {
        let rows = json["view"].as_array().unwrap().iter();
        rows.map(|row| row["text"].as_str().unwrap().to_owned())
            .collect()
    };
    let json = report(&running(&["--extension-allow", "sort", "--json"]));
    assert_eq!(json["message"], "file says this about the file");
    assert_eq!(json["problem"], Value::Null);
    assert_eq!(rows(&json), ["one", "two"]);

    // A saved decision is for one program, and this is the hash of another.
    let saved = json!({"version": 1, "extensions": [{
        "id": "file-type",
        "sha256": artifact_hash(Path::new(manifest)),
        "program": {"command": "sort {document}", "sha256": "00".repeat(32)},
        "decision": "allow",
    }]});
    fs::create_dir_all(root.join("hiewbie")).unwrap();
    let path = root.join("hiewbie").join("extension-grants.json");
    fs::write(path, serde_json::to_vec(&saved).unwrap()).unwrap();
    let json = report(&running(&["--json"]));
    assert_eq!(json["message"], "file was not run");
    assert_eq!(
        json["problem"],
        "sort is not the program of the saved decision"
    );
    let other = refusal(&running(&["--extension-allow", "rm"]));
    assert!(other.contains("names sort, diec"), "{other}");
}

/// A file of the folder `plugins`.
fn plugin(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../plugins/{name}"))
}

/// The path, type, value, offset and length of every field.
#[cfg(unix)]
fn parsed(report: &Value) -> Vec<[String; 5]> {
    let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
    let rows = report["view"].as_array().unwrap().iter();
    rows.map(|row| {
        let (field, target) = (&row["field"], &row["target"]);
        [
            text(&field["path"]),
            text(&field["type"]),
            text(&field["value"]),
            text(&target["offset"]),
            text(&target["length"]),
        ]
    })
    .collect()
}

// NTFS would reserve the whole length.
#[cfg(unix)]
#[test]
fn a_description_reads_a_small_part_of_a_large_file() {
    use std::io::{Seek as _, SeekFrom, Write as _};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let parcel = fs::read(plugin("ksy/tests/parcel.bin")).unwrap();
    // A sparse file of 5 GiB with the format near its end.
    let start = 5 * (1 << 30) - 4096_u64;
    let mut file = fs::File::create(root.join("large.bin")).unwrap();
    file.set_len(start + 4096).unwrap();
    file.seek(SeekFrom::Start(start)).unwrap();
    file.write_all(&parcel).unwrap();
    drop(file);
    let (module, schema) = (plugin("ksy/ksy.hxe"), plugin("ksy/tests/parcel.ksy"));
    let schema = format!("schema={}", schema.display());
    let offset = format!("{start:x}");
    let json = report(&invoke(
        root,
        &[
            "--run-extension",
            module.to_str().unwrap(),
            "--extension-argument",
            &schema,
            "--extension-argument",
            "start=Cursor",
            "--offset",
            &offset,
            "--json",
            "large.bin",
        ],
    ));
    assert_eq!(json["document"]["length"], (start + 4096).to_string());
    assert!(json["document"]["modified"].is_string());
    assert_eq!(json["arguments"][1]["value"], "Cursor");
    let digest = json["arguments"][0]["sha256"].as_str().unwrap();
    assert_eq!(digest, artifact_hash(&plugin("ksy/tests/parcel.ksy")));
    let fields = parsed(&json);
    let field = |path: &str| {
        let found = fields.iter().find(|field| field[0] == path);
        found.unwrap_or_else(|| panic!("no {path}")).clone()
    };
    let at = |offset: u64| (start + offset).to_string();
    assert_eq!(field("number")[1..], ["u2be", "4660 (0x1234)", &at(8), "2"]);
    assert_eq!(
        field("items[1].code")[1..],
        ["u2le:codes", "9, without a name", &at(0x15), "2"]
    );
    assert_eq!(field("total")[1..], ["value", "10 (0xA)", "-", "-"]);
}

#[cfg(unix)]
#[test]
fn an_external_parser_gives_fields_by_the_same_contract() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut wav = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
    wav.extend(44100_u32.to_le_bytes());
    wav.extend(176_400_u32.to_le_bytes());
    wav.extend([4, 0, 16, 0]);
    wav.extend(b"data\x04\0\0\0\x01\x02\x03\x04");
    fs::write(root.join("tone.wav"), &wav).unwrap();
    let module = plugin("parser-output/parser-output.hxe");
    let programs = plugin("parser-output/tests");
    let path = std::env::join_paths(
        std::iter::once(programs).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let run = |file: &str, more: &[&str]| {
        let arguments = ["--run-extension", module.to_str().unwrap(), file];
        command(root, &[&arguments[..], more].concat())
            .env("PATH", &path)
            .output()
            .unwrap()
    };
    let refused = refusal(&run("tone.wav", &["--json"]));
    assert!(refused.contains("was not allowed to run"), "{refused}");

    let allowed = ["--extension-allow", "hiewbie-parser", "--json"];
    let json = report(&run("tone.wav", &allowed));
    assert_eq!(json["message"], "12 fields");
    let fields = parsed(&json);
    let expected = [
        ["_root", "wav.py_1.0", "", "-", "-"],
        ["riff", "id", "RIFF", "0", "4"],
        ["size", "u4le", "40", "4", "4"],
        ["wave", "id", "WAVE", "8", "4"],
        ["chunks[0]", "chunk", "fmt", "12", "24"],
        ["chunks[0].size", "u4le", "16", "16", "4"],
        ["chunks[0].format", "u2le", "1", "20", "2"],
        ["chunks[0].channels", "u2le", "2", "22", "2"],
        ["chunks[0].rate", "u4le", "44100", "24", "4"],
        ["chunks[0].bits", "u2le", "16", "34", "2"],
        ["chunks[1]", "chunk", "data", "36", "12"],
        ["chunks[1].size", "u4le", "4", "40", "4"],
    ];
    assert_eq!(fields, expected.map(|field| field.map(str::to_owned)));

    // A file that ends early is never shown as complete.
    fs::write(root.join("short.wav"), &wav[..30]).unwrap();
    let json = report(&run("short.wav", &allowed));
    assert_eq!(
        json["message"],
        "Incomplete: chunks[0].bits: the file ends at 1E"
    );
}

#[cfg(unix)]
#[test]
fn detect_it_easy_shows_its_findings_and_the_parts_of_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("toy.exe"), b"MZ......OVERLAY text").unwrap();
    fs::write(root.join("base.exe"), b"BASE").unwrap();
    let module = plugin("detect-it-easy/detect-it-easy.hxe");
    let programs = std::iter::once(plugin("detect-it-easy/tests"));
    let path = std::env::var_os("PATH").unwrap();
    let with = std::env::join_paths(programs.chain(std::env::split_paths(&path))).unwrap();
    let run = |path: &std::ffi::OsStr, more: &[&str]| {
        let arguments = ["--run-extension", module.to_str().unwrap(), "--json"];
        command(root, &[&arguments[..], more].concat())
            .env("PATH", path)
            .output()
            .unwrap()
    };
    let allowed = ["--extension-allow", "diec"];
    let json = report(&run(&with, &["toy.exe"]));
    assert_eq!(json["message"], "diec was not allowed to run");
    assert_eq!(json["view"].as_array().unwrap().len(), 0);

    let json = report(&run(&with, &[&allowed[..], &["toy.exe"]].concat()));
    let rows = json["view"].as_array().unwrap();
    let texts: Vec<_> = rows
        .iter()
        .map(|row| row["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        texts,
        [
            "PE32",
            "  Linker: Toy Linker(1.0)",
            "  Binary in Overlay",
            "    Format: text of toy.exe"
        ]
    );
    assert_eq!(rows[2]["target"], json!({"offset": "8", "length": "12"}));
    assert_eq!(json["message"], "2 findings");
    let deep = ["--extension-argument", "scan=Deep and heuristic", "toy.exe"];
    let json = report(&run(&with, &[&allowed[..], &deep].concat()));
    assert_eq!(json["message"], "3 findings, 1 of them guesses");
    // The program explains a problem in its own words and ends with 0.
    let json = report(&run(&with, &[&allowed[..], &["base.exe"]].concat()));
    assert_eq!(json["message"], "diec: Cannot load database: /opt/die/db");
    let json = report(&run(
        root.as_os_str(),
        &[&allowed[..], &["toy.exe"]].concat(),
    ));
    assert_eq!(
        json["message"],
        "diec is not in PATH, or it did not end by itself"
    );
}

#[test]
fn a_python_script_makes_a_file_and_changes_a_copy() {
    let python = ["python3", "py"].iter().any(|name| {
        let version = Command::new(name).arg("--version").output();
        version.is_ok_and(|output| output.status.success())
    });
    if !python {
        eprintln!("no Python on this computer: the script was not run");
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("input.bin"), b"abcdef").unwrap();
    fs::write(
        root.join("make.py"),
        "import hiew, hiewbie\n\
         print('\u{df}\u{20ac}', hiew.FileRead(1, 2))\n\
         hiewbie.mark(2, 3, 'here')\n\
         hiewbie.derive('made', bytes(range(256)) * 4096)\n",
    )
    .unwrap();
    let run = |name: &str, script: &str, more: &[&str]| {
        let module = plugin(&format!("{name}/{name}.hxe"));
        let script = format!("script={script}");
        let arguments = [
            "--run-extension",
            module.to_str().unwrap(),
            "--extension-argument",
            &script,
            "input.bin",
        ];
        invoke(root, &[&arguments[..], more].concat())
    };
    let allowed = ["--extension-allow", "python3", "--extension-allow", "py"];

    let json = report(&run("python", "make.py", &["--json"]));
    assert_eq!(json["message"], "Python was not allowed to run");
    let output = [&allowed[..], &["--json", "--extension-output", "made.bin"]].concat();
    let json = report(&run("python", "make.py", &output));
    assert_eq!(json["message"], "The script ended", "{json}");
    let rows: Vec<_> = json["view"].as_array().unwrap().iter().collect();
    assert_eq!(rows[0]["text"], "Open made, 1048576 bytes");
    assert_eq!(rows[1]["text"], "here");
    assert_eq!(rows[1]["target"]["offset"], "2");
    assert_eq!(rows[2]["text"], "\u{df}\u{20ac} (2, b'bc')");
    let made = fs::read(root.join("made.bin")).unwrap();
    assert_eq!(made.len(), 1 << 20);
    assert!(made.iter().zip((0..=255_u8).cycle()).all(|(a, b)| *a == b));

    // A change needs a decision for this plugin, and goes to a copy.
    let script = "import hiew\nhiew.FileWrite(1, b'BC')\nhiew.FileWrite(5, b'F')\n";
    fs::write(root.join("change.py"), script).unwrap();
    let copy = [&allowed[..], &["--extension-copy", "copy.bin"]].concat();
    assert!(refusal(&run("python-edit", "change.py", &copy)).contains("approval required"));
    let digest = artifact_hash(&plugin("python-edit/python-edit.hxe"));
    decide(root, "python-edit", &digest, "allow");
    let output = run("python-edit", "change.py", &copy);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(root.join("copy.bin")).unwrap(), b"aBCdeF");
    assert_eq!(fs::read(root.join("input.bin")).unwrap(), b"abcdef");
}

#[test]
fn one_hxe_runs_after_renaming_without_any_sibling_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let installed = root.join("renamed.hxe");
    fs::copy(example("int3-runs"), &installed).unwrap();
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    fs::write(root.join("input.bin"), [0xcc; 8]).unwrap();

    let first = report(&invoke(
        root,
        &["--run-extension", "renamed.hxe", "--json", "input.bin"],
    ));
    assert_eq!(first["findings"][0]["label"], "int3 padding");
    let digest = first["extension"]["sha256"].clone();
    fs::rename(&installed, root.join("other-name.HXE")).unwrap();
    let second = report(&invoke(
        root,
        &["--run-extension", "other-name.HXE", "--json", "input.bin"],
    ));
    assert_eq!(second["extension"]["sha256"], digest);
    assert_eq!(second["findings"], first["findings"]);
    assert!(!installed.exists());
}

#[test]
fn legacy_text_bare_wasm_and_non_hxe_names_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let bytes = fs::read(example("int3-runs")).unwrap();
    let artifact = Artifact::parse(&bytes).unwrap();
    let raw = artifact.module_bytes();
    fs::write(root.join("legacy.wasm"), &raw).unwrap();
    let digest: String = Sha256::digest(&raw)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let old = format!(
        "hiewbie-extension 2\nid=legacy\nname=Legacy\nversion=1\n\
         module=legacy.wasm\nsha256={digest}\ninput=window\n"
    );
    fs::write(root.join("legacy.hxe"), old).unwrap();
    fs::write(root.join("bare.hxe"), raw).unwrap();
    fs::write(root.join("wrong.wasm"), &bytes).unwrap();
    fs::write(root.join("source.hxe"), artifact.manifest()).unwrap();
    fs::write(root.join("input.bin"), [0xcc; 8]).unwrap();

    for filename in ["legacy.hxe", "bare.hxe", "wrong.wasm", "source.hxe"] {
        let output = invoke(root, &["--run-extension", filename, "--json", "input.bin"]);
        let error = refusal(&output);
        assert!(!error.is_empty(), "{filename}");
    }
    assert_eq!(fs::read(root.join("input.bin")).unwrap(), [0xcc; 8]);
}

#[test]
fn renamed_artifacts_keep_grants_but_changed_metadata_requires_a_new_decision() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let original = fs::read(example(NOP_ID)).unwrap();
    let path = root.join("original.hxe");
    fs::write(&path, &original).unwrap();
    decide(root, NOP_ID, &artifact_hash(&path), "allow");
    fs::rename(&path, root.join("renamed.hxe")).unwrap();
    fs::write(root.join("input.bin"), [0xcc; 8]).unwrap();

    let output = invoke(
        root,
        &[
            "--run-extension",
            "renamed.hxe",
            "--extension-block",
            "0:8",
            "--extension-copy",
            "first.bin",
            "input.bin",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read(root.join("first.bin")).unwrap(), [0x90; 8]);

    let parsed = Artifact::parse(&original).unwrap();
    let changed = parsed.manifest().replacen(
        "name=Int3 padding to NOP",
        "name=Updated padding converter",
        1,
    );
    assert_ne!(changed, parsed.manifest());
    let path = root.join("renamed.hxe");
    fs::write(&path, repack(&changed, &original)).unwrap();
    let output = invoke(
        root,
        &[
            "--run-extension",
            "renamed.hxe",
            "--extension-block",
            "0:8",
            "--extension-copy",
            "second.bin",
            "input.bin",
        ],
    );
    assert!(refusal(&output).contains("approval required"));
    assert!(!root.join("second.bin").exists());
    assert_eq!(fs::read(root.join("input.bin")).unwrap(), [0xcc; 8]);
}

#[test]
fn the_chip8_listing_runs_headless_and_its_decoder_needs_a_contribution() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let program = [
        0x00, 0xe0, 0xa2, 0x0c, 0x60, 0x0c, 0x61, 0x08, 0xd0, 0x15, 0x12, 0x0a, 0xf0, 0x90, 0x90,
        0x90, 0xf0,
    ];
    fs::write(root.join("demo.ch8"), program).unwrap();
    let plugin = example("chip8-decoder");
    let plugin = plugin.to_str().unwrap();
    let json = report(&invoke(
        root,
        &[
            "--run-extension",
            plugin,
            "--extension-block",
            "0:11",
            "--json",
            "demo.ch8",
        ],
    ));
    assert_eq!(json["message"], "9 CHIP-8 instructions", "{json}");
    let rows: Vec<&str> = json["view"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["text"].as_str().unwrap())
        .collect();
    assert_eq!(rows[0], "0200  00E0  CLS", "{json}");
    assert_eq!(rows[5], "020A  120A  JP #20A", "{json}");
    assert_eq!(rows.len(), 9, "{json}");
    assert_eq!(json["view"][1]["target"]["offset"], "2");

    // Without --contribution, the decoder needs the editor's loaded
    // extension; the command line names both ways.
    let error = refusal(&invoke(
        root,
        &["--disassemble", "--arch", "chip8-decoder.chip8", "demo.ch8"],
    ));
    assert!(
        error.contains("--arch chip8-decoder.chip8 is the decoder of an extension"),
        "{error}"
    );
    assert!(error.contains("--contribution decoder:chip8"), "{error}");
}

/// The BNK1 cartridge of the banked-map README: a fixed bank, two
/// switchable banks and the NMI, RESET and IRQ vectors.
fn banked_cartridge() -> Vec<u8> {
    let mut cartridge = b"BNK1\x02".to_vec();
    cartridge.resize(16, 0);
    let mut fixed = vec![0xa9, 0x01, 0x20, 0x00, 0x80, 0x4c, 0x05, 0xf0, 0x40];
    fixed.resize(0xffa, 0xea);
    fixed.extend([0x08, 0xf0, 0x00, 0xf0, 0x08, 0xf0]);
    cartridge.extend(fixed);
    for bank in [&[0xa2, 0x00, 0x60][..], &[0xa0, 0x01, 0xea, 0x60]] {
        let start = cartridge.len();
        cartridge.extend(bank);
        cartridge.resize(start + 0x1000, 0xea);
    }
    cartridge
}

#[test]
fn the_banked_map_layout_runs_headless_and_refuses_other_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let cartridge = banked_cartridge();
    assert_eq!(cartridge.len(), 0x3010);
    fs::write(root.join("demo.bnk"), &cartridge).unwrap();
    let plugin = example("banked-map");
    let plugin = plugin.to_str().unwrap();
    let json = report(&invoke(
        root,
        &["--run-extension", plugin, "--json", "demo.bnk"],
    ));
    assert_eq!(
        json["message"], "BNK1 cartridge with 2 switchable banks",
        "{json}"
    );
    let rows: Vec<&str> = json["view"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            "Header      BNK1, 2 switchable banks",
            "0000-07FF   RAM, no file bytes",
            "8000-8FFF   Switchable bank 0",
            "8000-8FFF   Switchable bank 1",
            "E000-EFFF   Mirror of F000-FFFF",
            "F000-FFFF   Fixed bank",
            "Vector      NMI F008",
            "Vector      RESET F000",
            "Vector      IRQ F008",
        ],
        "{json}"
    );
    assert_eq!(json["view"][3]["target"]["offset"], "8208");
    assert_eq!(json["view"][7]["target"]["offset"], "4108");
    // The layout reads the document; the file stays as it was.
    assert_eq!(fs::read(root.join("demo.bnk")).unwrap(), cartridge);

    // A truncated cartridge has no layout and no map.
    fs::write(root.join("short.bnk"), &cartridge[..0x2000]).unwrap();
    let json = report(&invoke(
        root,
        &["--run-extension", plugin, "--json", "short.bnk"],
    ));
    assert_eq!(json["message"], "Not a BNK1 cartridge", "{json}");
}

/// The HDF1 file of the header-fields README: version 1, flags 101b, load
/// address 8000, title DEMO, region Europe and a 32-byte payload.
fn hdf1_file() -> Vec<u8> {
    let mut bytes = b"HDF1\x01\x05\x80\x00DEMO".to_vec();
    bytes.resize(24, 0);
    bytes.extend([3, 0, 0, 0, 32, 0, 0xd1, 0x02]);
    bytes.extend([0; 32]);
    bytes
}

#[test]
fn the_header_fields_command_runs_headless_and_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let file = hdf1_file();
    fs::write(root.join("demo.hdf"), &file).unwrap();
    let plugin = example("header-fields");
    let plugin = plugin.to_str().unwrap();
    let json = report(&invoke(
        root,
        &["--run-extension", plugin, "--json", "demo.hdf"],
    ));
    assert_eq!(json["message"], "HDF1 header, version 1", "{json}");
    let rows: Vec<&str> = json["view"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            "Version         1",
            "Flags           00000101",
            "Load address    8000",
            "Title           DEMO",
            "Region          Europe",
            "Payload length  0020",
            "Checksum        02D1 correct",
        ],
        "{json}"
    );
    assert_eq!(json["view"][3]["target"]["offset"], "8");
    // The command reads the document; the pages are a contribution.
    assert_eq!(fs::read(root.join("demo.hdf")).unwrap(), file);

    fs::write(root.join("other.bin"), b"plain bytes").unwrap();
    let json = report(&invoke(
        root,
        &["--run-extension", plugin, "--json", "other.bin"],
    ));
    assert_eq!(json["message"], "Not an HDF1 file", "{json}");
}

/// The PXT1 file of the tile-pixels README: three 1-bit and four 2-bit tiles.
fn pxt1_file() -> Vec<u8> {
    let mut bytes = b"PXT1\x03\x04\x00\x00".to_vec();
    bytes.extend([0x3c, 0x42, 0xa5, 0x81, 0xa5, 0x99, 0x42, 0x3c]);
    bytes.extend([0x00, 0x66, 0xff, 0xff, 0x7e, 0x3c, 0x18, 0x00]);
    bytes.extend([0x18, 0x3c, 0x7e, 0xff, 0x18, 0x18, 0x18, 0x00]);
    bytes.extend([0x33; 8]);
    bytes.extend([0x0f; 8]);
    bytes.extend([0x3c, 0x42, 0xb1, 0xa1, 0x81, 0x83, 0x46, 0x3c]);
    bytes.extend([0x00, 0x3c, 0x7e, 0x7e, 0x7e, 0x7c, 0x38, 0x00]);
    bytes.extend([0xff, 0x10, 0x10, 0xff, 0xff, 0x01, 0x01, 0xff]);
    bytes.extend([0xef, 0xef, 0xef, 0x00, 0xfe, 0xfe, 0xfe, 0x00]);
    for _ in 0..8 {
        bytes.extend([0x55, 0xaa]);
    }
    bytes
}

#[test]
fn the_tiles_command_runs_headless_and_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let file = pxt1_file();
    fs::write(root.join("demo.pxt"), &file).unwrap();
    let plugin = example("tile-pixels");
    let plugin = plugin.to_str().unwrap();
    let json = report(&invoke(
        root,
        &["--run-extension", plugin, "--json", "demo.pxt"],
    ));
    assert_eq!(json["message"], "PXT1: 3 1-bit and 4 2-bit tiles", "{json}");
    let rows: Vec<&str> = json["view"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            "1-bit tile 0",
            "1-bit tile 1",
            "1-bit tile 2",
            "2-bit tile 0",
            "2-bit tile 1",
            "2-bit tile 2",
            "2-bit tile 3",
        ],
        "{json}"
    );
    assert_eq!(json["view"][3]["target"]["offset"], "32");
    // The command reads the document; the grid is a contribution.
    assert_eq!(fs::read(root.join("demo.pxt")).unwrap(), file);

    fs::write(root.join("other.bin"), b"plain bytes").unwrap();
    let json = report(&invoke(
        root,
        &["--run-extension", plugin, "--json", "other.bin"],
    ));
    assert_eq!(json["message"], "Not a PXT1 file", "{json}");
}

/// The CHIP-8 program of the chip8-decoder README.
const CHIP8_PROGRAM: [u8; 17] = [
    0x00, 0xe0, 0xa2, 0x0c, 0x60, 0x0c, 0x61, 0x08, 0xd0, 0x15, 0x12, 0x0a, 0xf0, 0x90, 0x90, 0x90,
    0xf0,
];

fn texts(rows: &Value, key: &str) -> Vec<String> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row[key].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn sass_reports_direct_targets_unknown_and_truncated_slots() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let decode = |bytes: &[u8], start: &str, count: &str| {
        fs::write(root.join("sample"), bytes).unwrap();
        report(&decode_sample(
            root,
            "sass/sass",
            &["--json", "--offset", start, "--count", count],
        ))
    };
    let image = include_bytes!("../../../tests/fixtures/gpu/sass-sm90.cubin");
    let rows = decode(image, "B70", "2");
    let branch = &rows["instructions"][0];
    assert_eq!(branch["text"], "@P1 BRA 0xaf0");
    assert_eq!(branch["length"], 16);
    assert_eq!(
        branch["operands"],
        json!([
            {"role": "mnemonic", "start": 0, "end": 7},
            {"role": "address", "start": 8, "end": 13},
        ])
    );
    assert_eq!(branch["targets"][0]["kind"], "branch");
    assert_eq!(branch["targets"][0]["address"], "2800");
    assert_eq!(rows["instructions"][1]["offset"], "2944");
    assert_eq!(rows["instructions"][1]["operands"][1]["role"], "register");
    assert_eq!(rows["instructions"][1]["operands"][4]["role"], "immediate");
    assert_eq!(
        decode(image, "8E0", "1")["instructions"][0]["text"],
        "HMMA.16816.F32 R4,R4,R8,R12"
    );
    // Both the adjacent kernel and the following data are separate ranges.
    for last in ["9F0", "CF0"] {
        let rows = decode(image, last, "2");
        assert_eq!(rows["instructions"].as_array().unwrap().len(), 1);
        assert_eq!(rows["end"], "section", "{rows}");
    }
    let refs = report(&decode_sample(
        root,
        "sass/sass",
        &["--json", "--offset", "AF0", "--references"],
    ));
    assert_eq!(refs["references"]["rows"][0]["offset"], "2928");
    // Same valid opcode, different displacement. D00h starts constant
    // data, so keep the stored operand but do not offer a code target.
    let mut outside = *image;
    outside[0xb72] = 0x60;
    outside[0xb74..0xb78].copy_from_slice(&0u32.to_le_bytes());
    outside[0xb78..0xb7c].copy_from_slice(&0x03800000u32.to_le_bytes());
    let rows = decode(&outside, "B70", "1");
    assert_eq!(rows["instructions"][0]["text"], "@P1 BRA 0xd00");
    assert_eq!(rows["instructions"][0]["targets"], json!([]));

    // Same bytes relocated. The destination must move with the branch.
    let moved = decode(&image[0xa00..0xd00], "170", "1");
    assert_eq!(moved["instructions"][0]["targets"][0]["address"], "240");
    let mut invalid = image[0xb70..0xb80].to_vec();
    invalid[2] |= 1;
    for (input, status) in [
        (&[0xff; 16][..], "unknown"),
        (invalid.as_slice(), "unknown"),
        (&image[0xb70..0xb80], "unknown"), // target below byte zero
        (&image[0xb70..0xb7f], "truncated"),
    ] {
        let data = decode(input, "0", "1");
        let row = &data["instructions"][0];
        assert_eq!(row["status"], status, "{row}");
        assert!(row["targets"].as_array().unwrap().is_empty());
    }
}

#[test]
fn sass_requires_a_matching_profile_and_unambiguous_executable_section() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let reject = |bytes: &[u8], at: &str, reason: &str| {
        fs::write(root.join("sample"), bytes).unwrap();
        let error = refusal(&decode_sample(
            root,
            "sass/sass",
            &["--json", "--offset", at],
        ));
        assert!(
            error.contains(reason),
            "{at} expected {reason}, got {error}"
        );
    };
    let image = include_bytes!("../../../tests/fixtures/gpu/sass-sm90.cubin");
    let mismatch = "ELF profile does not match";
    for foreign in [
        &include_bytes!("../../../tests/fixtures/gpu/sass-sm80.cubin")[..],
        &include_bytes!("../../../tests/fixtures/gpu/sass-sm90a.cubin")[..],
    ] {
        reject(foreign, "B70", mismatch);
    }
    for data in ["0", "704", "D00"] {
        reject(image, data, "Outside executable ELF code");
    }
    // Retain the same instruction bytes while changing one ELF fact at a time.
    let mut changed = *image;
    changed[0x706] = 1;
    reject(&changed, "B70", mismatch);
    let refs = decode_sample(
        root,
        "sass/sass",
        &["--json", "--offset", "AF0", "--references"],
    );
    assert!(refusal(&refs).contains(mismatch));
    changed = *image;
    changed[0x14b8 + 8] &= !4; // clear SHF_EXECINSTR
    reject(&changed, "B70", "Outside executable ELF code");
    changed = *image;
    changed[0x14b8 + 24..0x14b8 + 32].copy_from_slice(&0x9f0u64.to_le_bytes());
    reject(&changed, "B70", "Overlapping ELF sections");
    // Point into the section header table without touching any other section.
    changed[0x14b8 + 24..0x14b8 + 32].copy_from_slice(&0x1140u64.to_le_bytes());
    reject(&changed, "1140", "Overlapping ELF sections");
    reject(&image[..0xc00], "B70", "ELF");
}

#[test]
fn the_chip8_decoder_runs_headless_as_a_contribution() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("demo.ch8"), CHIP8_PROGRAM).unwrap();
    let plugin = example("chip8-decoder");
    let plugin = plugin.to_str().unwrap();
    let decode = |options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin, "--contribution"];
        arguments.extend(options);
        arguments.push("demo.ch8");
        invoke(root, &arguments)
    };

    // The raw base gives the addresses, as in Code.
    let json = report(&decode(&["decoder", "--base", "200", "--json"]));
    assert_eq!(json["schema_version"], 3, "{json}");
    assert_eq!(json["contribution"]["point"], "decoder");
    assert_eq!(json["contribution"]["version"], 2);
    assert_eq!(json["contribution"]["name"], "chip8-decoder.chip8");
    assert_eq!(json["profile"], Value::Null);
    let instructions = &json["instructions"];
    assert_eq!(
        texts(instructions, "text"),
        [
            "CLS",
            "LD I, #20C",
            "LD V0, #0C",
            "LD V1, #08",
            "DRW V0, V1, #5",
            "JP #20A",
            "",
            "SNE V0, V9",
            "",
        ],
        "{json}"
    );
    assert_eq!(
        texts(instructions, "status"),
        [
            "ok",
            "ok",
            "ok",
            "ok",
            "ok",
            "ok",
            "unknown",
            "ok",
            "truncated"
        ]
    );
    assert_eq!(instructions[0]["offset"], "0");
    assert_eq!(instructions[0]["address"], "512");
    assert_eq!(instructions[0]["bytes"], "00E0");
    assert_eq!(
        instructions[1]["operands"],
        json!([
            {"start": 0, "end": 2, "role": "mnemonic"},
            {"start": 3, "end": 4, "role": "register"},
            {"start": 6, "end": 10, "role": "address"},
        ])
    );
    assert_eq!(
        instructions[5]["targets"],
        json!([{"kind": "jump", "address": "522"}])
    );
    assert_eq!(instructions[8]["length"], 1);
    assert_eq!(json["end"], "file");

    // --address alone goes there; with a position it names that position.
    let text = decode(&[
        "decoder:chip8",
        "--base",
        "200",
        "--address",
        "20A",
        "--count",
        "1",
    ]);
    assert!(text.status.success(), "{text:?}");
    assert_eq!(
        String::from_utf8(text.stdout).unwrap(),
        "Extension: CHIP-8 decoder 1.0.0 (chip8-decoder)\n\
         Decoder: CHIP-8 (chip8-decoder.chip8), 12-bit addresses\n\
         Profile: the decoder's default\n\
         FO 000000000000000A 20A  120A  JP #20A  -> jump 20A\n\
         End: the count of instructions\n"
    );
    let json = report(&decode(&[
        "decoder",
        "--offset",
        "2",
        "--address",
        "300",
        "--count",
        "2",
        "--cpu",
        "chip8-decoder.chip8.schip",
        "--arch",
        "chip8-decoder.chip8",
        "--json",
    ]));
    assert_eq!(json["profile"], "chip8-decoder.chip8.schip", "{json}");
    assert_eq!(texts(&json["instructions"], "address"), ["768", "770"]);
    assert_eq!(json["instructions"][0]["offset"], "2");
    assert_eq!(json["end"], "count");

    // The address space ends at FFF.
    let json = report(&decode(&[
        "decoder",
        "--offset",
        "0",
        "--address",
        "FFC",
        "--json",
    ]));
    assert_eq!(texts(&json["instructions"], "address"), ["4092", "4094"]);
    assert_eq!(json["end"], "address_space");

    for (options, expected) in [
        (
            &["decoder", "--cpu", "chip8-decoder.chip8.xo"][..],
            "is not a profile of chip8-decoder.chip8; its profiles are \
             chip8-decoder.chip8.cosmac-vip, chip8-decoder.chip8.schip",
        ),
        (
            &["decoder:z80"],
            "has no decoder z80; its decoders are chip8",
        ),
        (
            &["decoder", "--arch", "other.chip8"],
            "names a decoder of other, not of chip8-decoder",
        ),
        (
            &["decoder", "--arch", "x86-32"],
            "takes the --arch of an extension's decoder",
        ),
        (
            &["decoder", "--offset", "0", "--address", "1000"],
            "does not fit the 12-bit addresses of CHIP-8",
        ),
        (&["decoder", "--bank", "0:1"], "has none"),
        (
            &["decoder", "--count", "0"],
            "--count requires a decimal count",
        ),
        (
            &["decoder", "--count", "1025"],
            "--count requires a decimal count",
        ),
        (
            &["decoder", "--extension-block", "0:2"],
            "does not take --extension-block",
        ),
        (&["address-map"], "does not contribute address-map"),
        (&["pixels"], "does not contribute pixels"),
    ] {
        let error = refusal(&decode(options));
        assert!(error.contains(expected), "{options:?}: {error}");
    }
    let error = refusal(&invoke(
        root,
        &["--arch", "chip8-decoder.chip8", "demo.ch8"],
    ));
    assert!(error.contains("--contribution decoder:chip8"), "{error}");
    assert_eq!(fs::read(root.join("demo.ch8")).unwrap(), CHIP8_PROGRAM);

    // A reply that the host refuses stops the command with nothing printed.
    let manifest = fs::read_to_string(example("chip8-decoder").with_extension("manifest"))
        .unwrap()
        .replace("decoder=chip8:CHIP-8:2:2:12", "decoder=chip8:CHIP-8:1:1:12");
    let artifact = repack(&manifest, &fs::read(example("chip8-decoder")).unwrap());
    fs::write(root.join("short.hxe"), artifact).unwrap();
    let error = refusal(&invoke(
        root,
        &[
            "--run-extension",
            "short.hxe",
            "--contribution",
            "decoder",
            "demo.ch8",
        ],
    ));
    assert!(
        error.starts_with("hiewbie: the decoder chip8-decoder.chip8 stopped: "),
        "{error}"
    );
}

#[test]
fn the_header_of_a_file_selects_the_decoder_and_its_profile() {
    use toy_machine_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("base.elf"), images::elf(images::MACHINE, 1)).unwrap();
    fs::write(root.join("toy.elf"), images::elf(images::MACHINE, 2)).unwrap();
    fs::write(root.join("toy.exe"), images::pe(images::MACHINE)).unwrap();
    fs::write(root.join("toy.macho"), images::macho(images::CPU_TYPE, 0)).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/plugins/toy-machine/toy-machine.hxe");
    let plugin = plugin.to_str().unwrap();
    let decode = |file: &str, options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin, "--contribution", "decoder"];
        arguments.extend(options);
        arguments.push(file);
        invoke(root, &arguments)
    };
    let json = report(&decode("toy.elf", &["--entry", "--count", "10", "--json"]));
    assert_eq!(json["contribution"]["version"], 2, "{json}");
    assert_eq!(json["contribution"]["name"], "toy-machine.toy");
    assert_eq!(json["profile"], "toy-machine.toy.extended");
    assert_eq!(json["profile_from_header"], true);
    let instructions = json["instructions"].as_array().unwrap();
    assert_eq!(
        instructions
            .iter()
            .map(|row| (
                row["text"].as_str().unwrap(),
                row["length"].as_u64().unwrap(),
                row.get("delay_slot").is_some()
            ))
            .collect::<Vec<_>>(),
        [
            ("LDI R1, #1234", 4, false),
            ("JSR 00400110", 2, false),
            ("LDI R2, #0005", 4, true),
            ("BRA 00400100", 2, false),
            ("NOP", 2, true),
            ("MUL R3", 2, false),
            ("LDV R4", 16, false),
            ("LDW R5", 18, false),
            ("RTS", 2, false),
            ("NOP", 2, true),
        ],
        "{json}"
    );

    let text = |file: &str, options: &[&str]| {
        let output = decode(file, options);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    // The byte column has room for the longest instruction.
    let row = |offset: u32, bytes: &str, text: &str| {
        format!(
            "FO {offset:016X} {:016X}  {bytes:<36}  {text}\n",
            offset + 0x0040_0000
        )
    };
    assert_eq!(
        text("toy.elf", &["--entry", "--count", "3"]),
        [
            "Extension: Toy machine 1.0.0 (toy-machine)\n\
             Decoder: Toy machine (toy-machine.toy), 64-bit addresses\n\
             Profile: Toy extended (toy-machine.toy.extended), from the file's header\n",
            &row(0x100, "01011234", "LDI R1, #1234"),
            &row(0x104, "0305", "JSR 00400110  -> call 0000000000400110"),
            &row(0x106, "01020005", "LDI R2, #0005 ; delay slot"),
            "End: the count of instructions\n",
        ]
        .concat()
    );
    // --references searches the file as the list in the editor does.
    let json = report(&decode(
        "toy.elf",
        &["--address", "400110", "--references", "--json"],
    ));
    assert_eq!(json["profile_from_header"], true);
    assert_eq!(json["end"], "file");
    assert!(json.get("instructions").is_none(), "{json}");
    assert_eq!(
        json["references"],
        serde_json::json!({
            "target": 0x0040_0110.to_string(),
            "rows": [{
                "offset": 0x104.to_string(),
                "address": 0x0040_0104.to_string(),
                "kind": "Branch",
                "bytes": "0305",
            }],
        })
    );
    assert!(
        text("toy.elf", &["--offset", "110", "--references"]).ends_with(
            "References to 0000000000400110:\n\
             FO 0000000000000104 0000000000400104  0305  Branch\n\
             End: the end of the file\n"
        )
    );
    let none = text("toy.exe", &["--address", "401020", "--references"]);
    assert!(none.ends_with("References to 0000000000401020:\nEnd: the end of the file\n"));
    for (options, expected) in [
        (
            &["--offset", "110", "--address", "200", "--references"][..],
            "--references needs an address that the file or its map has",
        ),
        (&["--address", "900000", "--references"], "--address 900000"),
    ] {
        let output = decode("toy.elf", options);
        assert!(!output.status.success() && output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(expected), "{error}");
    }
    // A start in the delay slot reads the branch in front of it.
    for options in [
        &["--offset", "106", "--count", "1"][..],
        &["--address", "400106", "--count", "1"],
    ] {
        assert!(
            text("toy.elf", options).contains("LDI R2, #0005 ; delay slot"),
            "{options:?}"
        );
    }
    // The flags of this file name the base profile, and --cpu wins.
    let base = &["--offset", "10E", "--count", "1"];
    assert!(text("base.elf", base).contains("Profile: Toy base (toy-machine.toy.base), from"));
    assert!(text("base.elf", base).contains("  #UNK\n"));
    let chosen = text(
        "base.elf",
        &[base, &["--cpu", "toy-machine.toy.extended"][..]].concat(),
    );
    assert!(
        chosen.contains("Profile: Toy extended (toy-machine.toy.extended)\n"),
        "{chosen}"
    );
    assert!(chosen.contains("MUL R3"), "{chosen}");
    // The files have different byte orders, and --endian overrides them.
    assert!(text("toy.exe", &["--entry", "--count", "1"]).contains("LDI R1, #3412"));
    assert!(text("toy.exe", &["--entry", "--count", "6"]).contains("MUL R3"));
    let macho = text("toy.macho", &["--entry", "--count", "2"]);
    assert!(
        macho.contains("Profile: the decoder's default\n"),
        "{macho}"
    );
    assert!(macho.contains("JSR 100000110"), "{macho}");
    let big = text("toy.exe", &["--entry", "--count", "1", "--endian", "big"]);
    assert!(big.contains("LDI R1, #1234"), "{big}");
}

#[test]
fn a_riscv_file_decodes_headless_with_the_profile_of_its_header() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let header = images::Header {
        machine: images::EM_RISCV,
        wide: true,
        big: false,
        flags: 5,
    };
    fs::write(root.join("app"), images::elf(header, &images::RISCV)).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/riscv/riscv.hxe");
    let decode = |options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder", "app"]);
        arguments.extend(options);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let listing = decode(&["--entry", "--count", "8"]);
    assert!(
        listing.contains("Profile: RV64GC (riscv.riscv.rv64gc), from the file's header\n"),
        "{listing}"
    );
    for row in [
        "0000000000010100  EF00C000",
        "  jal 0x1010c  -> call 000000000001010C\n",
        "  beqz a0,0x10100  -> branch 0000000000010100\n",
        "  li a0,5\n",
        "  ret\n",
        "  addi sp,sp,-16\n",
        "  ld a5,8(sp)\n",
        "  ecall\n",
        "  j 0x10100  -> jump 0000000000010100\n",
    ] {
        assert!(listing.contains(row), "{row}: {listing}");
    }
    let references = decode(&["--entry", "--references"]);
    assert_eq!(references.matches("  Branch\n").count(), 2, "{references}");
}

#[test]
fn the_banked_map_runs_headless_as_a_contribution() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let cartridge = banked_cartridge();
    fs::write(root.join("demo.bnk"), &cartridge).unwrap();
    let plugin = example("banked-map");
    let plugin = plugin.to_str().unwrap();
    let map = |options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin, "--contribution"];
        arguments.extend(options);
        arguments.push("demo.bnk");
        invoke(root, &arguments)
    };

    let json = report(&map(&["address-map", "--json"]));
    assert_eq!(json["contribution"]["point"], "address-map", "{json}");
    assert_eq!(json["contribution"]["name"], "banked-map.cpu");
    assert_eq!(json["address_bits"], 16);
    let layout = &json["address_map"];
    assert_eq!(
        layout["ranges"],
        json!([
            {"start": "0", "end": "2047", "slot": null, "offset": null, "access": "rw"},
            {"start": "32768", "end": "36863", "slot": 0, "offset": "4112", "access": "rx"},
            {"start": "61440", "end": "65535", "slot": null, "offset": "16", "access": "rx"},
        ]),
        "{json}"
    );
    assert_eq!(
        layout["mirrors"],
        json!([{"start": "57344", "end": "61439", "of": "61440"}])
    );
    assert_eq!(
        layout["slots"],
        json!([{"slot": 0, "name": "Switchable", "banks": 2, "selected": null, "shown": 0}])
    );
    assert_eq!(texts(&layout["banks"], "offset"), ["4112", "8208"]);
    assert_eq!(texts(&layout["vectors"], "name"), ["NMI", "RESET", "IRQ"]);
    assert_eq!(layout["vectors"][1]["entry"], true);
    assert!(layout.get("address").is_none());

    // An address to its file offset, and a file offset to its address.
    let json = report(&map(&[
        "address-map",
        "--address",
        "E005",
        "--offset",
        "2010",
        "--json",
    ]));
    let layout = &json["address_map"];
    assert_eq!(
        layout["address"],
        json!({"address": "57349", "offset": "21"}),
        "{json}"
    );
    assert_eq!(
        layout["offset"],
        json!({
            "address": null,
            "offset": "8208",
            "reason": "Switchable bank 1 is not selected",
        })
    );
    let json = report(&map(&[
        "address-map",
        "--bank",
        "0:1",
        "--address",
        "100",
        "--offset",
        "2010",
        "--json",
    ]));
    let layout = &json["address_map"];
    assert_eq!(layout["slots"][0]["selected"], 1, "{json}");
    assert_eq!(layout["slots"][0]["shown"], 1);
    assert_eq!(layout["ranges"][1]["offset"], "8208");
    assert_eq!(
        layout["offset"],
        json!({"address": "32768", "offset": "8208"})
    );
    assert_eq!(
        layout["address"]["reason"],
        "address 100 has no file bytes in the address map of BNK1 CPU (banked-map.cpu)"
    );

    let text = map(&["address-map:cpu", "--address", "4000"]);
    assert!(text.status.success(), "{text:?}");
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.starts_with(
            "Extension: Banked cartridge map 1.0.0 (banked-map)\n\
             Address space: BNK1 CPU (banked-map.cpu), 16-bit addresses\n\
             Ranges (3):\n  0000-07FF  no file bytes  rw\n"
        ),
        "{text}"
    );
    assert!(
        text.ends_with(
            "Address 4000: address 4000 is not in the address map of BNK1 CPU (banked-map.cpu)\n"
        ),
        "{text}"
    );

    for (options, expected) in [
        (
            &["address-map", "--bank", "0:2"][..],
            "--bank 0:2: slot 0 (Switchable) has banks 0 to 1",
        ),
        (&["address-map", "--bank", "1:0"], "--bank 1:0: "),
        (
            &["address-map", "--bank", "0:0", "--bank", "0:1"],
            "selects slot 0 more than once",
        ),
        (
            &["address-map:ram"],
            "has no address space ram; its space is cpu",
        ),
        (&["address-map", "--count", "2"], "does not take --count"),
        (&["address-map", "--entry"], "does not take --entry"),
    ] {
        let error = refusal(&map(options));
        assert!(error.contains(expected), "{options:?}: {error}");
    }
    assert_eq!(fs::read(root.join("demo.bnk")).unwrap(), cartridge);

    // The module has no map for a cartridge that is not complete.
    fs::write(root.join("short.bnk"), &cartridge[..0x2000]).unwrap();
    let error = refusal(&invoke(
        root,
        &[
            "--run-extension",
            plugin,
            "--contribution",
            "address-map",
            "short.bnk",
        ],
    ));
    assert!(
        error.contains("the map of banked-map has no range for this file"),
        "{error}"
    );
}

#[test]
fn the_header_fields_screens_run_headless_and_edit_only_a_copy() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let file = hdf1_file();
    fs::write(root.join("demo.hdf"), &file).unwrap();
    let plugin = example("header-fields");
    let plugin = plugin.to_str().unwrap();
    let screens = |keys: &[&str], options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin, "--contribution", "format-view"];
        for key in keys {
            arguments.extend(["--extension-key", key]);
        }
        arguments.extend(options);
        arguments.push("demo.hdf");
        invoke(root, &arguments)
    };
    let shown = |keys: &[&str]| report(&screens(keys, &["--json"]));

    // The first screen, as F8 shows it.
    let json = shown(&[]);
    assert_eq!(json["contribution"]["point"], "format-view", "{json}");
    assert_eq!(json["contribution"]["name"], "header-fields");
    assert_eq!(json["contribution"]["version"], 2);
    assert_eq!(json["keys"], json!([]));
    assert_eq!(json["windows"].as_array().unwrap().len(), 1);
    assert_eq!(json["windows"][0]["form"], "fields");
    let lines = &json["windows"][0]["lines"];
    assert_eq!(
        lines[0],
        json!({"text": "00000000: Magic           HDF1", "role": "selected", "item": 0})
    );
    assert_eq!(lines[3]["text"], "00000006: Load address    8000");
    assert_eq!(lines[8]["text"], "          Flag bits \u{25ba}");
    assert_eq!(
        json["function_keys"],
        json!([
            {
                "key": "F3",
                "label": "Edit",
                "description": "This row has no field",
                "available": false,
            },
            {
                "key": "F8",
                "label": "Header",
                "description": "Show the editor's own header page for this file",
                "available": true,
            },
        ])
    );
    assert_eq!(json["notice"], "HDF1 header, version 1");
    assert_eq!(json["proposed_edit"], Value::Null);

    // Enter opens the page of a row, Esc goes back, and Esc closes the view.
    let json = shown(&["End", "Up", "Enter"]);
    assert_eq!(json["keys"], json!(["End", "Up", "Enter"]));
    assert_eq!(json["notice"], "Flags 00000101");
    assert_eq!(
        json["windows"][0]["lines"][0]["text"],
        "00000005: Bit 0     Payload checksum  set"
    );
    let json = shown(&["End", "Up", "Enter", "Esc"]);
    assert_eq!(json["notice"], "HDF1 header, version 1");
    assert_eq!(json["action"], Value::Null);
    let json = shown(&["End", "Up", "Enter", "Esc", "Esc"]);
    assert_eq!(json["action"], json!({"action": "close"}));
    // A row without a page goes to its bytes.
    let json = shown(&["Down", "Enter"]);
    assert_eq!(
        json["action"],
        json!({"action": "offset", "offset": "4", "mode": "keep"})
    );

    // A list over the header page.
    let region = ["Down", "Down", "Down", "Down", "Down", "F3"];
    let json = shown(&region);
    assert_eq!(json["windows"][1]["form"], "list");
    assert_eq!(json["windows"][1]["title"], " Region ");
    assert_eq!(
        json["windows"][1]["lines"][3],
        json!({"text": "Europe", "role": "selected", "item": 3})
    );
    let json = shown(&[&region[..], &["Home", "Enter"]].concat());
    assert_eq!(
        json["review"][0],
        " Region changes, and the checksum follows it"
    );

    let text = screens(&["Down", "F3"], &[]);
    assert!(text.status.success(), "{text:?}");
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.starts_with(
            "Extension: HDF1 header 2.0.0 (header-fields)\n\
             Format view: HDF1 header (header-fields)\n\
             Keys: Down F3\n\
             Window: fields\n  00000000: Magic           HDF1\n\
             > 00000004: Version         1\n"
        ),
        "{text}"
    );
    assert!(
        text.ends_with("Prompt: Version, Value: 1 (text)\n"),
        "{text}"
    );

    // An answer gives the module's proposal, not applied.
    let title = ["Down", "Down", "Down", "Down", "F3", "=1234"];
    let json = shown(&title);
    assert_eq!(
        json["review"][0],
        " Title changes, and the checksum follows it"
    );
    assert_eq!(
        json["proposed_edit"],
        json!({
            "offset": "8",
            "length": "23",
            "changed_bytes": 5,
            "changed_ranges": 2,
            "length_change": "0",
            "approval": "required",
            "copied": false,
        })
    );
    // The copy needs the saved Always decision and leaves the input as it was.
    let copy = ["--extension-copy", "copy.hdf"];
    let error = refusal(&screens(&title, &copy));
    assert!(error.contains("approval required"), "{error}");
    assert!(!root.join("copy.hdf").exists());
    let sha256 = artifact_hash(&example("header-fields"));
    decide(root, "header-fields", &sha256, "allow");
    let json = report(&screens(&title, &[&copy[..], &["--json"]].concat()));
    assert_eq!(json["proposed_edit"]["copied"], true, "{json}");
    assert_eq!(json["proposed_edit"]["approval"], "allowed");
    let copied = fs::read(root.join("copy.hdf")).unwrap();
    assert_eq!(&copied[8..12], b"1234");
    assert_eq!(&copied[30..32], [0x76, 0x02]);
    assert_eq!(copied.len(), file.len());
    assert_eq!(fs::read(root.join("demo.hdf")).unwrap(), file);
    // An existing file is never replaced.
    let error = refusal(&screens(&title, &copy));
    assert!(error.contains("already exists"), "{error}");
    assert_eq!(fs::read(root.join("copy.hdf")).unwrap(), copied);

    // A key that the editor would not pass on ends the command.
    let load = ["Down", "Down", "Down", "F3"];
    let too_large = [&load[..], &["=12345"]].concat();
    assert_eq!(
        shown(&too_large)["alert"],
        "The value is too large for the field"
    );
    for (keys, options, expected) in [
        (
            &["F3"][..],
            &[][..],
            "--extension-key F3: This row has no field",
        ),
        (
            &["F4"],
            &[],
            "--extension-key F4: the screen has no such key",
        ),
        (&["=1"], &[], "--extension-key =1: no prompt is open"),
        (
            &[&load[..], &["Down"]].concat(),
            &[],
            "--extension-key Down: the prompt Load address is open",
        ),
        (
            &[&too_large[..], &["Enter"]].concat(),
            &[],
            "--extension-key Enter: the screen says: The value is too large",
        ),
        (
            &[&title[..], &["Down"]].concat(),
            &[],
            "--extension-key Down: the screen already proposes a change",
        ),
        (
            &["Esc", "Down"],
            &[],
            "--extension-key Down: the view is closed",
        ),
        (&["Shift+F3"], &[], "--extension-key Shift+F3 is not a key"),
        (
            &["Down"],
            &["--extension-copy", "x.hdf"],
            "the extension proposed no change; no copy written",
        ),
        (&[], &["--extension-copy", "x.hdf"], "needs --extension-key"),
        (&[], &["--address", "1"], "does not take --address"),
    ] {
        let error = refusal(&screens(keys, options));
        assert!(error.contains(expected), "{keys:?} {options:?}: {error}");
    }
    let point = |point| {
        refusal(&invoke(
            root,
            &[
                "--run-extension",
                plugin,
                "--contribution",
                point,
                "demo.hdf",
            ],
        ))
    };
    assert!(point("format-view:1").contains("takes no page"));
    assert!(
        point("decoder")
            .contains("does not contribute decoder: its manifest has no contributes=decoder line")
    );
    assert!(!root.join("x.hdf").exists());
    assert_eq!(fs::read(root.join("demo.hdf")).unwrap(), file);
}

#[test]
fn the_tile_pixels_grid_runs_headless_as_a_contribution() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let file = pxt1_file();
    fs::write(root.join("demo.pxt"), &file).unwrap();
    let plugin = example("tile-pixels");
    let plugin = plugin.to_str().unwrap();
    let grid = |options: &[&str], name: &str| {
        let mut arguments = vec!["--run-extension", plugin, "--contribution"];
        arguments.extend(options);
        arguments.push(name);
        invoke(root, &arguments)
    };

    let json = report(&grid(&["pixels:grid", "--json"], "demo.pxt"));
    assert_eq!(json["contribution"]["point"], "pixels", "{json}");
    assert_eq!(json["contribution"]["name"], "tile-pixels.grid");
    let pixels = &json["pixels"];
    assert_eq!(
        (pixels["width"].clone(), pixels["height"].clone()),
        (json!(32), json!(18))
    );
    assert_eq!(pixels["message"], "PXT1: 3 1-bit and 4 2-bit tiles");
    assert_eq!(pixels["palette"][4], json!({"index": 4, "color": "5a5a5a"}));
    let rows = pixels["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 18);
    assert_eq!(rows[0], "00333300000000000003300044444444");
    assert_eq!(rows[17], "00112233001111001111111130303030");
    assert_eq!(pixels["cells"].as_array().unwrap().len(), 7);
    assert_eq!(
        pixels["cells"][3],
        json!({"x": 0, "y": 10, "width": 8, "height": 8, "offset": "32", "length": "16"})
    );

    let text = grid(&["pixels"], "demo.pxt");
    assert!(text.status.success(), "{text:?}");
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(
        text.starts_with(
            "Extension: PXT1 tiles 1.0.0 (tile-pixels)\n\
             Pixel view: PXT1 tiles (tile-pixels.grid), 32 x 18 cells\n\
             Message: PXT1: 3 1-bit and 4 2-bit tiles\n\
             Palette: 0=0f380f 1=306230 2=8bac0f 3=9bbc0f 4=5a5a5a\n\
             Rows (18):\n  00333300000000000003300044444444\n"
        ),
        "{text}"
    );
    assert!(
        text.ends_with("  24,10 8x8 FO 0000000000000050+10\n"),
        "{text}"
    );

    fs::write(root.join("other.bin"), b"plain bytes").unwrap();
    let json = report(&grid(&["pixels", "--json"], "other.bin"));
    assert_eq!(json["pixels"]["width"], 0, "{json}");
    assert_eq!(json["pixels"]["message"], "Not a PXT1 file");

    for (options, expected) in [
        (
            &["pixels:tiles"][..],
            "has no pixel view tiles; its pixel views are grid",
        ),
        (
            &["pixels", "--extension-copy", "x.pxt"],
            "does not take --extension-copy",
        ),
        (
            &["pixels", "--extension-key", "F3"],
            "does not take --extension-key",
        ),
    ] {
        let error = refusal(&grid(options, "demo.pxt"));
        assert!(error.contains(expected), "{options:?}: {error}");
    }
    assert_eq!(fs::read(root.join("demo.pxt")).unwrap(), file);
}

/// A module whose `hiewbie_analyze`, `hiewbie_event`, `hiewbie_update`,
/// `hiewbie_decode`, `hiewbie_map` and `hiewbie_screen` run `unreachable`,
/// encoded by the `Guest` builder of the hiewbie-plugin tests.
const TRAPPING_MODULE: &str = "0061736d01000000014c0d6000017f60017f017f60000060027f7f017f6000017e60\
037e7f7f017f60027f7f0060037f7f7f017f60047e7e7f7f0060047f7e7f7f017f60017f017e60057f7e7f7f7f017f60017\
e017f021001076869657762696504726561640005030a090001010003010b0c0c050401010102079c010a066d656d6f7279\
02000b686965776269655f61626900010d686965776269655f696e70757400020f686965776269655f616e616c797a65000\
30e686965776269655f6f757470757400040d686965776269655f6576656e7400050e686965776269655f75706461746500\
060e686965776269655f6465636f646500070b686965776269655f6d617000080e686965776269655f73637265656e00090\
a2a09040041010b0600418080020b0300000b040041000b0300000b0300000b0300000b0300000b0300000b";

#[test]
fn a_contribution_that_fails_prints_nothing_and_changes_no_byte() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let module: Vec<u8> = (0..TRAPPING_MODULE.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&TRAPPING_MODULE[at..at + 2], 16).unwrap())
        .collect();
    let manifest = "hiewbie-extension 4\nkind=plugin\nid=trapping\nname=Trapping\nversion=1\n\
         input=document\ncontributes=decoder@1\ncontributes=address-map@2\n\
         contributes=format-view@2\ncontributes=pixels@1\ndecoder=one:One:1:1:8\n\
         address-space=cpu:CPU:8\ncommand=show:-:Show:Show the grid\nplacement=show:index\n\
         applies=show:document,idle\nview=grid:show:Grid:pixels\nsubscribe=grid:revision\n";
    fs::write(
        root.join("trapping.hxe"),
        pack(manifest, Some(&module)).unwrap(),
    )
    .unwrap();
    fs::write(root.join("a.bin"), CHIP8_PROGRAM).unwrap();
    for (point, expected) in [
        ("decoder", "the decoder trapping.one stopped: "),
        (
            "address-map",
            "the map of trapping stopped for this document: ",
        ),
        ("format-view", "the format view of trapping stopped: "),
        ("pixels", "the pixel view trapping.grid stopped: "),
    ] {
        let output = invoke(
            root,
            &[
                "--run-extension",
                "trapping.hxe",
                "--contribution",
                point,
                "--json",
                "a.bin",
            ],
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let error = refusal(&output);
        assert!(
            error.starts_with(&format!("hiewbie: {expected}")),
            "{error}"
        );
        assert!(error.contains("trap"), "{error}");
    }
    assert_eq!(fs::read(root.join("a.bin")).unwrap(), CHIP8_PROGRAM);
    let names: Vec<_> = fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn mips_files_decode_headless_and_name_the_decoder_of_an_exchange() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let write = |name: &str, entry, flags, code: &[u8]| {
        let header = images::Header {
            machine: images::EM_MIPS,
            wide: false,
            big: true,
            flags,
        };
        fs::write(root.join(name), images::elf_at(header, entry, code)).unwrap();
    };
    write("mips16", images::ELF_CODE, 0x7400_1000, &images::MIPS16);
    write(
        "micro",
        images::ELF_CODE | 1,
        0x7200_1000,
        &images::MICROMIPS,
    );
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/mips/mips.hxe");
    let decode = |file: &str, options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(options);
        arguments.push(file);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let decoder = ["--contribution", "decoder", "--entry", "--count"];
    let listing = decode("mips16", &[&decoder[..], &["3"]].concat());
    for row in [
        "Decoder: MIPS (mips.mips), 64-bit addresses\n",
        "Profile: MIPS32 Release 2 (mips.mips.mips32r2), from the file's header\n",
        "0000000000010100  74004044",
        "  jalx 0x10110  -> call 0000000000010110 (mips.mips16)\n",
        "  nop ; delay slot\n",
        "  beqz v0,0x10100  -> branch 0000000000010100\n",
    ] {
        assert!(listing.contains(row), "{row}: {listing}");
    }
    let json = decode("mips16", &[&decoder[..], &["1", "--json"]].concat());
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(
        json.to_string().contains(r#""decoder":"mips.mips16""#),
        "{json}"
    );

    // The function is decoded with the other decoder by name.
    let listing = decode(
        "mips16",
        &[
            "--contribution",
            "decoder:mips16",
            "--address",
            "10110",
            "--count",
            "6",
        ],
    );
    for row in [
        "Profile: 32-bit registers (mips.mips16.32), from the file's header\n",
        "  addiu sp,-32\n",
        "  jal 0x10110  -> call 0000000000010110\n",
        "  jalx 0x10100  -> call 0000000000010100 (mips.mips)\n",
    ] {
        assert!(listing.contains(row), "{row}: {listing}");
    }

    // An odd entry point selects the decoder.
    let listing = decode("micro", &[&decoder[..], &["8"]].concat());
    for row in [
        "Decoder: microMIPS (mips.micromips), 64-bit addresses\n",
        "Profile: 32-bit registers (mips.micromips.32), from the file's header\n",
        "0000000000010100  4FF1",
        "  jal 0x10100  -> call 0000000000010100\n",
        "  bnezc a0,0x10100  -> branch 0000000000010100\n",
    ] {
        assert!(listing.contains(row), "{row}: {listing}");
    }
}

#[test]
fn a_loongarch_file_decodes_headless_with_the_profile_of_its_header() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/loongarch/loongarch.hxe");
    for (file, wide, profile, add) in [
        (
            "la64",
            true,
            "LA64 (loongarch.loongarch.la64)",
            "  add.d $a0,$a0,$a1\n",
        ),
        ("la32", false, "LA32 (loongarch.loongarch.la32)", "84941000"),
    ] {
        let header = images::Header {
            machine: images::EM_LOONGARCH,
            wide,
            big: false,
            flags: 0x43,
        };
        fs::write(root.join(file), images::elf(header, &images::LOONGARCH)).unwrap();
        let plugin = plugin.to_str().unwrap();
        let mut arguments = vec!["--run-extension", plugin, "--contribution", "decoder"];
        arguments.extend(["--entry", "--count", "12", file]);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        let heading = format!("Profile: {profile}, from the file's header\n");
        for row in [
            &heading[..],
            "0000000000010100  00180054",
            "  bl 0x10118  -> call 0000000000010118\n",
            "  beqz $a0,0x10100  -> branch 0000000000010100\n",
            add,
            "  ret\n",
            "  b 0x10100  -> jump 0000000000010100\n",
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
        assert_eq!(listing.contains("add.d"), wide, "{listing}");
    }
}

#[test]
fn ia64_files_decode_headless() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/ia64/ia64.hxe");
    let plugin = plugin.to_str().unwrap();
    let header = images::Header {
        machine: images::EM_IA_64,
        wide: true,
        big: true,
        flags: 0x10,
    };
    for (image, code) in [
        (
            images::pe(images::PE_IA64, true, &images::IA64),
            images::PE_CODE,
        ),
        (images::elf(header, &images::IA64), images::ELF_CODE),
    ] {
        fs::write(root.join("sample"), image).unwrap();
        let output = invoke(
            root,
            &[
                "--run-extension",
                plugin,
                "--contribution",
                "decoder",
                "--entry",
                "--count",
                "23",
                "sample",
            ],
        );
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        let function = code + images::IA64_FUNCTION;
        let last = code + images::IA64_LAST;
        for row in [
            "Profile: Itanium, all processors (ia64.ia64.itanium), from the file's header\n",
            "  M alloc r32=ar.pfs,6,5,0\n",
            "  X movl r2=0x123456789abcdef0 ;;\n",
            &format!("  B (p06) br.cond.dptk.few {code:#x}  -> branch {code:016X}\n"),
            &format!("  M chk.s.m r14,{last:#x}  -> branch {last:016X}\n"),
            &format!("  B br.call.sptk.many b0={function:#x} ;;  -> call {function:016X}\n"),
            &format!("  B brp.ret.sptk b0,{last:#x}\n"),
            &format!("  B br.few {code:#x} ;;  -> jump {code:016X}\n"),
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
        // Only the first row of a bundle has an address.
        let rows: Vec<&str> = listing
            .lines()
            .filter(|line| line.starts_with("FO "))
            .collect();
        assert_eq!(rows.len(), 23);
        assert_eq!(&rows[0][20..46], format!("{code:016X}  0100190A"));
        assert_eq!(&rows[1][20..46], "                  05100200");
        assert_eq!(&rows[2][20..46], "                  00800167");

        // An address can name a slot. JSON has its place in the bundle.
        let output = invoke(
            root,
            &[
                "--run-extension",
                plugin,
                "--contribution",
                "decoder",
                "--address",
                &format!("{:x}", code + 0x11),
                "--count",
                "2",
                "--json",
                "sample",
            ],
        );
        let json = report(&output);
        let rows = &json["instructions"];
        assert_eq!(rows[0]["address"], (code + 0x11).to_string());
        assert_eq!(rows[0]["length"], 11);
        assert_eq!(
            rows[0]["bundle"],
            serde_json::json!({
                "address": (code + 0x10).to_string(),
                "slot": 1,
                "first_bit": 46,
                "bits": 82,
            })
        );
        assert_eq!(rows[1]["bundle"]["slot"], 0);
    }
}

#[test]
fn efi_byte_code_images_decode_headless() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/ebc/ebc.hxe");
    let plugin = plugin.to_str().unwrap();
    for (image, code) in [
        (
            images::pe(images::PE_EBC, true, &images::EBC),
            images::PE_CODE,
        ),
        (images::te(images::PE_EBC, &images::EBC), images::TE_CODE),
    ] {
        fs::write(root.join("sample"), image).unwrap();
        let output = invoke(
            root,
            &[
                "--run-extension",
                plugin,
                "--contribution",
                "decoder",
                "--entry",
                "--count",
                "14",
                "sample",
            ],
        );
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        let function = code + images::EBC_FUNCTION;
        let string = code + images::EBC_STRING;
        let jump = code + 0x28;
        for row in [
            "Profile: EBC virtual machine 1.0 (ebc.ebc.vm1), from the file's header\n",
            "  MOVqw R0,R0(-2,-128)\n",
            &format!("  MOVRELw R1,{string:#x}  -> read {string:016X}\n"),
            &format!("  CALL32 {function:#x}  -> call {function:016X}\n"),
            &format!("  JMP8cs {jump:#x}  -> branch {jump:016X}\n"),
            "  MOVqq @R1(+1,+8),@R2(-1,-16)\n",
            &format!("  JMP32a {code:#x}  -> jump {code:016X}\n"),
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
    }
}

#[test]
fn a_raw_6502_image_decodes_headless_with_the_chosen_processor() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let image = [0x20, 6, 8, 0xd0, 0xfe, 0xea, 0x80, 2, 0x0f, 0x12, 5, 0x4c];
    fs::write(root.join("demo.bin"), image).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/mos6502/mos6502.hxe");
    for (options, expected) in [
        (
            &[][..],
            "Profile: the decoder's default\n\
             FO 0000000000000000 0800  200608  JSR $0806  -> call 0806\n\
             FO 0000000000000003 0803  D0FE    BNE $0803  -> branch 0803\n\
             FO 0000000000000005 0805  EA      NOP\n\
             FO 0000000000000006 0806  80      #UD ; undocumented\n",
        ),
        (
            &["--cpu", "mos6502.mos6502.6502x"],
            "FO 0000000000000006 0806  8002    NOP #$02 ; undocumented\n\
             FO 0000000000000008 0808  0F1205  SLO $0512 ; ASL+ORA  -> write 0512\n",
        ),
        (
            &["--cpu", "mos6502.mos6502.r65c02"],
            "FO 0000000000000006 0806  8002    BRA $080A  -> branch 080A\n\
             FO 0000000000000008 0808  0F1205  BBR0 $12,$0810  -> branch 0810\n",
        ),
    ] {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder", "--base", "800"]);
        arguments.extend(options);
        arguments.push("demo.bin");
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

#[test]
fn a_raw_huc6280_image_decodes_headless_with_the_chosen_processor() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let image = [
        0x53, 1, 0x73, 0, 0x20, 0, 0x30, 0x10, 0, 0x44, 1, 0x60, 0x93, 1, 0, 0x20,
    ];
    fs::write(root.join("demo.pce"), image).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/huc6280/huc6280.hxe");
    for (options, expected) in [
        (
            &[][..],
            "Profile: the decoder's default\n\
             FO 0000000000000000 E000  5301            TAM #$01\n\
             FO 0000000000000002 E002  73002000301000  TII $2000,$3000,$0010  -> read 2000, write 3000\n\
             FO 0000000000000009 E009  4401            BSR $E00C  -> call E00C\n\
             FO 000000000000000B E00B  60              RTS\n\
             FO 000000000000000C E00C  93010020        TST #$01,$2000  -> read 2000\n",
        ),
        // A plain 65C02 has none of these instructions.
        (
            &["--cpu", "huc6280.huc6280.65c02"],
            "FO 0000000000000000 E000  53              #UD ; reserved NOP\n\
             FO 0000000000000001 E001  0173            ORA ($73,X)\n",
        ),
    ] {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder", "--base", "E000"]);
        arguments.extend(options);
        arguments.push("demo.pce");
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

#[test]
fn a_game_boy_cartridge_has_its_code_banks_and_header_headless() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut image = gameboy_images::cartridge(1, 4);
    fs::write(root.join("demo.gb"), &image).unwrap();
    image[0x14d] ^= 1;
    fs::write(root.join("wrong.gb"), &image).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/gameboy/gameboy.hxe");
    let run = |options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.push("--contribution");
        arguments.extend(options);
        invoke(root, &arguments)
    };
    let error = refusal(&run(&["decoder", "--endian", "big", "demo.gb"]));
    assert!(
        error.contains("--endian needs a decoder of decoder@2"),
        "{error}"
    );
    for (options, expected) in [
        (
            &["decoder", "--entry", "--count", "2", "demo.gb"][..],
            "FO 0000000000000100 0100  00      NOP\n\
             FO 0000000000000101 0101  C35001  JP $0150  -> jump 0150\n",
        ),
        (
            &["decoder", "--address", "150", "--count", "5", "wrong.gb"],
            "FO 0000000000000150 0150  CD0040  CALL $4000  -> call 4000\n\
             FO 0000000000000153 0153  CD6001  CALL $0160  -> call 0160\n\
             FO 0000000000000156 0156  E044    LDH ($FF44),A  -> write FF44\n\
             FO 0000000000000158 0158  22      LD (HL+),A\n\
             FO 0000000000000159 0159  CB37    SWAP A\n",
        ),
        (
            &["decoder", "--bank", "0:3", "--address", "4000", "demo.gb"],
            "FO 000000000000C000 4000  3E03    LD A,$03\n",
        ),
        (
            &["address-map", "--bank", "0:2", "demo.gb"],
            "4000-7FFF  FO 0000000000008000  slot 0  rx\n",
        ),
        (&["format-view", "wrong.gb"], "WRONG, the bytes give "),
    ] {
        let output = run(options);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    let output = run(&["decoder", "--address", "4000", "demo.gb"]);
    assert!(!output.status.success());
    let reason = String::from_utf8(output.stderr).unwrap();
    assert!(
        reason.contains("address 4000 has no file bytes in the address map of Game Boy CPU"),
        "{reason}"
    );
}

#[test]
fn a_raw_z80_image_decodes_headless_with_the_chosen_processor() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let image = [
        0xc3, 5, 1, 0, 0, 0xcd, 0x34, 0x12, 0xdd, 0x7c, 0x3a, 0, 1, 0xed,
    ];
    fs::write(root.join("demo.com"), image).unwrap();
    fs::write(root.join("rom.bin"), [0x18, 2, 0, 0, 0x10, 0xfe]).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/z80/z80.hxe");
    for (options, file, expected) in [
        (
            &["--base", "0", "--arch", "z80.z80"][..],
            "rom.bin",
            "Decoder: Zilog Z80 (z80.z80), 16-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 0000  1802      JR 0004h  -> jump 0004\n\
             FO 0000000000000002 0002  00        NOP\n\
             FO 0000000000000003 0003  00        NOP\n\
             FO 0000000000000004 0004  10FE      DJNZ 0004h  -> branch 0004\n",
        ),
        (
            &["--base", "100", "--arch", "z80.z80"],
            "demo.com",
            "FO 0000000000000000 0100  C30501    JP 0105h  -> jump 0105\n\
             FO 0000000000000003 0103  00        NOP\n\
             FO 0000000000000004 0104  00        NOP\n\
             FO 0000000000000005 0105  CD3412    CALL 1234h  -> call 1234\n\
             FO 0000000000000008 0108  DD7C      #UD ; undocumented\n\
             FO 000000000000000A 010A  3A0001    LD A,(0100h)  -> read 0100\n\
             FO 000000000000000D 010D  ED        #TRUNC\n",
        ),
        // The name of a profile has the name of its decoder.
        (
            &["--base", "100", "--cpu", "z80.z80.z80x"],
            "demo.com",
            "  LD A,IXH ; undocumented\n",
        ),
        (
            &["--base", "100", "--cpu", "z80.8080.8080"],
            "demo.com",
            "FO 0000000000000000 0100  C30501  JMP 0105h  -> jump 0105\n",
        ),
    ] {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder"]);
        arguments.extend(options);
        arguments.push(file);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    // Without a name both decoders are possible.
    let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
    arguments.extend(["--contribution", "decoder", "--base", "0", "rom.bin"]);
    let output = invoke(root, &arguments);
    assert!(!output.status.success());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("declares the decoders z80, 8080"), "{text}");
}

#[test]
fn a_raw_8051_image_decodes_headless_with_the_chosen_processor() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let image = [
        0x02, 0x12, 0x34, 0x11, 0x23, 0xd2, 0x90, 0xd2, 0xca, 0x80, 0xfe, 0xa5, 0x90,
    ];
    fs::write(root.join("demo.bin"), image).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/mcs51/mcs51.hxe");
    for (options, expected) in [
        (
            &["--base", "100"][..],
            "Decoder: Intel 8051 (mcs51.8051), 16-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 0100  021234  LJMP 1234h  -> jump 1234\n\
             FO 0000000000000003 0103  1123    ACALL 0023h  -> call 0023\n\
             FO 0000000000000005 0105  D290    SETB P1.0\n\
             FO 0000000000000007 0107  D2CA    SETB 0C8h.2\n\
             FO 0000000000000009 0109  80FE    SJMP 0109h  -> jump 0109\n\
             FO 000000000000000B 010B  A5      #UD ; reserved\n\
             FO 000000000000000C 010C  90      #TRUNC\n",
        ),
        (
            &["--base", "100", "--cpu", "mcs51.8051.8052"],
            "  SETB TR2\n",
        ),
    ] {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder"]);
        arguments.extend(options);
        arguments.push("demo.bin");
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

#[test]
fn retro_programs_decode_headless_with_the_chosen_processor() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let chip8 = [0x22, 0x06, 0x12, 0, 0, 0xe0, 0xf0, 0, 0x12, 0x34, 0x33];
    let cosmac = [0xc0, 0x12, 0x34, 0x30, 5, 0xd3, 0x68, 0x83, 1, 2];
    let tms9900 = [
        0x06, 0xa0, 0x60, 0x0a, 0x10, 0xff, 0xc8, 0x20, 0x83, 0x00, 0x83, 0x02, 0x01, 0xc1,
    ];
    let m6809 = [
        0xbd, 0x12, 0x34, 0x17, 0, 0, 0x6e, 0x9f, 0xff, 0xfe, 0x10, 0x86, 0, 1,
    ];
    for (plugin, bytes, options, expected) in [
        (
            "chip8/chip8.hxe",
            &chip8[..],
            &["--base", "200"][..],
            "Decoder: CHIP-8 (chip8.chip8), 16-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 0200  2206      CALL 206h  -> call 0206\n\
             FO 0000000000000002 0202  1200      JP 200h  -> jump 0200\n\
             FO 0000000000000004 0204  00E0      CLS\n\
             FO 0000000000000006 0206  F000      #UNK\n\
             FO 0000000000000008 0208  1234      JP 234h  -> jump 0234\n\
             FO 000000000000000A 020A  33        #TRUNC\n",
        ),
        (
            "chip8/chip8.hxe",
            &chip8,
            &["--base", "200", "--cpu", "chip8.chip8.xochip"],
            "F0001234  LD I,1234h  -> read 1234\n",
        ),
        (
            "cosmac/cosmac.hxe",
            &cosmac,
            &["--base", "1200"],
            "Decoder: RCA CDP1802 (cosmac.1802), 16-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 1200  C01234    LBR 1234h  -> jump 1234\n\
             FO 0000000000000003 1203  3005      BR 1205h  -> jump 1205\n\
             FO 0000000000000005 1205  D3        SEP R3\n\
             FO 0000000000000006 1206  68        #UNK\n",
        ),
        (
            "cosmac/cosmac.hxe",
            &cosmac,
            &["--base", "1200", "--cpu", "cosmac.1802.1805"],
            "68830102  SCAL R3,0102h  -> call 0102\n",
        ),
        (
            "tms9900/tms9900.hxe",
            &tms9900,
            &["--base", "6000"],
            "Decoder: TI TMS9900 (tms9900.9900), 16-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 6000  06A0600A      BL @>600A  -> call 600A\n\
             FO 0000000000000004 6004  10FF          JMP >6004  -> jump 6004\n\
             FO 0000000000000006 6006  C82083008302  MOV @>8300,@>8302  -> read 8300, write 8302\n\
             FO 000000000000000C 600C  01C1          #UNK\n",
        ),
        (
            "tms9900/tms9900.hxe",
            &tms9900,
            &["--base", "6000", "--cpu", "tms9900.9900.9995"],
            "  MPYS R1\n",
        ),
        (
            "m6809/m6809.hxe",
            &m6809,
            &["--base", "C000"],
            "Decoder: Motorola 6809 (m6809.6809), 16-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 C000  BD1234      JSR 1234h  -> call 1234\n\
             FO 0000000000000003 C003  170000      LBSR 0C006h  -> call C006\n\
             FO 0000000000000006 C006  6E9FFFFE    JMP [0FFFEh]  -> vector FFFE\n\
             FO 000000000000000A C00A  1086        #UNK\n",
        ),
        (
            "m6809/m6809.hxe",
            &m6809,
            &["--base", "C000", "--cpu", "m6809.6809.6309"],
            "  LDW #0001h\n",
        ),
    ] {
        fs::write(root.join("demo.bin"), bytes).unwrap();
        let plugin = plugins.join(plugin);
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder"]);
        arguments.extend(options);
        arguments.push("demo.bin");
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

#[test]
fn a_gba_cartridge_has_its_code_addresses_and_header_headless() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut image = gba_images::image();
    fs::write(root.join("demo.gba"), &image).unwrap();
    image[0xbd] ^= 1;
    fs::write(root.join("wrong.gba"), &image).unwrap();
    // BLX of ARMv5T, and two bytes of an instruction of four.
    let code = [0x33, 0xff, 0x2f, 0xe1, 0x2e, 0x00];
    fs::write(root.join("code.bin"), code).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/gba/gba.hxe");
    let run = |options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.push("--contribution");
        arguments.extend(options);
        invoke(root, &arguments)
    };
    for (options, expected) in [
        (
            &["decoder:arm", "--entry", "--count", "1", "demo.gba"][..],
            "FO 0000000000000000 08000000  2E0000EA  b 0080000C0  -> jump 080000C0\n",
        ),
        (
            &[
                "decoder:arm",
                "--address",
                "80000e8",
                "--count",
                "3",
                "demo.gba",
            ],
            "FO 00000000000000E8 080000E8  080280E5  str r0,[r0,#0208]\n\
             FO 00000000000000EC 080000EC  10109FE5  ldr r1,[008000104]  -> read 08000104\n\
             FO 00000000000000F0 080000F0  05208FE2  adr r2,0080000FD  -> read 080000FD\n",
        ),
        (
            &[
                "decoder:thumb",
                "--address",
                "8000108",
                "--count",
                "1",
                "demo.gba",
            ],
            "FO 0000000000000108 08000108  7847      bx pc  -> jump 0800010C (gba.arm)\n",
        ),
        (
            &[
                "decoder:arm",
                "--bank",
                "0:1",
                "--entry",
                "--count",
                "1",
                "demo.gba",
            ],
            "FO 00000000000000C0 020000C0  070000EA  b 0020000E4  -> jump 020000E4\n",
        ),
        (
            &["decoder:arm", "--base", "3000000", "code.bin"],
            "FO 0000000000000000 03000000  33FF2FE1  #UD ; requires ARMv5T\n\
             FO 0000000000000004 03000004  2E00      #TRUNC\n",
        ),
        (
            &["address-map", "--address", "a000104", "demo.gba"],
            "Address 0A000104: FO 0000000000000104\n",
        ),
        (&["format-view", "wrong.gba"], "WRONG, the bytes give "),
    ] {
        let output = run(options);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    let output = run(&["decoder:arm", "--address", "8000200", "demo.gba"]);
    assert!(!output.status.success());
    let reason = String::from_utf8(output.stderr).unwrap();
    assert!(
        reason.contains("address 8000200 has no file bytes in the address map of Game Boy Advance"),
        "{reason}"
    );
}

#[test]
fn an_esp_image_has_its_segments_code_and_header_headless() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut image = esp_images::esp32();
    fs::write(root.join("esp32.bin"), &image).unwrap();
    *image.last_mut().unwrap() ^= 1;
    fs::write(root.join("wrong.bin"), &image).unwrap();
    fs::write(root.join("esp8266.bin"), esp_images::esp8266()).unwrap();
    fs::write(root.join("esp32s3.bin"), esp_images::esp32s3_flash()).unwrap();
    fs::write(root.join("esp32c3.bin"), esp_images::esp32c3()).unwrap();
    // `call8` of the next word and two bytes of an instruction of three.
    fs::write(root.join("code.bin"), [0x25, 0, 0, 0xa5, 1]).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/xtensa/xtensa.hxe");
    let run = |options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.push("--contribution");
        arguments.extend(options);
        invoke(root, &arguments)
    };
    for (options, expected) in [
        // The header names the chip, and the entry point starts the listing.
        (
            &["decoder", "--entry", "--count", "4", "esp32.bin"][..],
            "Decoder: Xtensa (xtensa.xtensa), 32-bit addresses\n\
             Profile: ESP32, LX6 (xtensa.xtensa.esp32), from the file's header\n\
             FO 0000000000000038 40080008  364100    entry a1,32\n\
             FO 000000000000003B 4008000B  21FDFF    l32r a2,0x40080000  -> read 40080000\n\
             FO 000000000000003E 4008000E  3802      l32i.n a3,a2,0\n\
             FO 0000000000000040 40080010  A50100    call8 0x4008002c  -> call 4008002C\n",
        ),
        (
            &[
                "decoder",
                "--address",
                "40100024",
                "--count",
                "1",
                "esp8266.bin",
            ],
            "FO 0000000000001044 40100024  364100    #UNK ; Windowed Register Option\n",
        ),
        (
            &[
                "decoder",
                "--cpu",
                "xtensa.xtensa.esp32",
                "--address",
                "40100024",
                "--count",
                "1",
                "esp8266.bin",
            ],
            "Profile: ESP32, LX6 (xtensa.xtensa.esp32)\n\
             FO 0000000000001044 40100024  364100    entry a1,32\n",
        ),
        (
            &[
                "decoder",
                "--address",
                "40374011",
                "--count",
                "1",
                "esp32s3.bin",
            ],
            "40374011  2E08CDE1  ee.vmulas.s16.qacc.ldbc.incp.qup q3,a2,q0,q1,q4,q5\n",
        ),
        // The boot loader in front of the program.
        (
            &[
                "decoder",
                "--bank",
                "0:0",
                "--entry",
                "--count",
                "2",
                "esp32s3.bin",
            ],
            "FO 0000000000000020 403C8700  364100    entry a1,32\n\
             FO 0000000000000023 403C8703  06FFFF    j 0x403c8703  -> jump 403C8703\n",
        ),
        (
            &[
                "decoder",
                "--base",
                "40081003",
                "--cpu",
                "xtensa.xtensa.esp32",
                "code.bin",
            ],
            "FO 0000000000000000 40081003  250000    call8 0x40081004  -> call 40081004\n\
             FO 0000000000000003 40081006  A501      #TRUNC\n",
        ),
        (
            &["address-map", "esp32.bin"],
            "Ranges (3):\n  \
             3FFB0000-3FFB0007  FO 0000000000000020  rw\n  \
             40080000-40080037  FO 0000000000000030  rwx\n  \
             400D0020-400D002F  FO 0000000000000090  rx\n\
             Vectors (1):\n  \
             40080008 Entry entry\n\
             Profile: ESP32, LX6 (xtensa.xtensa.esp32)\n",
        ),
        (
            &["address-map", "esp32c3.bin"],
            "Profile: a processor of another decoder\n",
        ),
        (
            &["address-map", "--address", "400d0028", "esp32.bin"],
            "Address 400D0028: FO 0000000000000098\n",
        ),
        (
            &["format-view", "wrong.bin"],
            "!000000AF  Checksum         00           WRONG, the segments give 01\n",
        ),
    ] {
        let output = run(options);
        assert!(output.status.success(), "{options:?}: {output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{options:?}: {expected}\n{text}");
    }
    // Scripts get the processor in JSON, or `-` for one of another decoder.
    for (file, cpu) in [("esp32.bin", "xtensa.xtensa.esp32"), ("esp32c3.bin", "-")] {
        let output = run(&["address-map", "--json", file]);
        assert!(output.status.success(), "{output:?}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["address_map"]["cpu"], cpu, "{report}");
    }
    // A target of the ROM and an address between two segments have no bytes.
    for address in ["40008534", "40090000"] {
        let output = run(&["decoder", "--address", address, "esp32.bin"]);
        assert!(!output.status.success());
        let reason = String::from_utf8(output.stderr).unwrap();
        let expected = format!("address {address} is not in the address map of ESP memory");
        assert!(reason.contains(&expected), "{reason}");
    }
}

/// The signature of the plugin matches these files, and none of them has a map. That
/// ends a command that shows addresses, unless the user gives them.
#[test]
fn a_file_without_a_map_keeps_its_screens_and_its_code() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // The header says that there is no segment.
    let mut damaged = esp_images::esp32();
    damaged[1] = 0;
    fs::write(root.join("damaged.bin"), damaged).unwrap();
    let code = [
        0xe9, 0x31, 0x21, 0xfc, 0xff, 0xc5, 0x00, 0x40, 0x36, 0x41, 0x00, 0x1d, 0xf0,
    ];
    fs::write(root.join("code.bin"), code).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/xtensa/xtensa.hxe");
    let run = |options: &str| {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.push("--contribution");
        arguments.extend(options.split(' '));
        invoke(root, &arguments)
    };
    for (options, expected) in [
        (
            "format-view damaged.bin",
            "!00000001  Segments         00           0, an image has 1 to 16\n",
        ),
        (
            "decoder --base 40080000 --cpu xtensa.xtensa.esp32 --count 2 code.bin",
            "FO 0000000000000000 40080000  E931      s32i.n a14,a1,12\n\
             FO 0000000000000002 40080002  21FCFF    l32r a2,0x4007fff4  -> read 4007FFF4\n",
        ),
        (
            "decoder --raw --count 1 code.bin",
            "FO 0000000000000000 00000000  E931      s32i.n a14,a1,12\n",
        ),
    ] {
        let output = run(options);
        assert!(output.status.success(), "{options}: {output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{options}: {expected}\n{text}");
    }
    for options in [
        "address-map damaged.bin",
        "decoder damaged.bin",
        "decoder --entry damaged.bin",
        "decoder --offset 38 damaged.bin",
        "decoder --address 40080008 damaged.bin",
        "decoder --bank 0:0 damaged.bin",
        "format-view --bank 0:0 damaged.bin",
    ] {
        let output = run(options);
        assert!(!output.status.success(), "{options}: {output:?}");
        let reason = String::from_utf8(output.stderr).unwrap();
        assert!(
            reason.ends_with("the map of xtensa has no range for this file\n"),
            "{options}: {reason}"
        );
    }
}

/// The largest image with a checked checksum, in the largest copy of a flash memory. The
/// fuel of one call has to be enough for its bytes and for the search of other images.
#[test]
fn a_program_of_16_mib_in_a_flash_copy_of_128_mib_has_a_checked_checksum() {
    const PROGRAM: u64 = 0x1_0000;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut header = esp_images::image(
        Some(esp_images::ESP32S3),
        0x4037_4000,
        &[(0x4200_0020, &[])],
    );
    // One segment of zeros, whose checksum is EFh.
    header.truncate(32);
    let length = 16 << 20_u32;
    header[28..32].copy_from_slice(&u32::to_le_bytes(length));
    let mut file = fs::File::create(root.join("flash.bin")).unwrap();
    file.set_len(128 << 20).unwrap();
    for (at, bytes) in [
        (PROGRAM, &header[..]),
        ((PROGRAM + 32 + u64::from(length)) | 15, &[0xef]),
    ] {
        file.seek(SeekFrom::Start(at)).unwrap();
        file.write_all(bytes).unwrap();
    }
    drop(file);
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/xtensa/xtensa.hxe");
    let output = invoke(
        root,
        &[
            "--run-extension",
            plugin.to_str().unwrap(),
            "--contribution",
            "format-view",
            "flash.bin",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("0101002F  Checksum         EF           correct\n"),
        "{text}"
    );
}

/// One IA-64 bundle with a `movl` in its second and third slots.
const MOVL_BUNDLE: [u8; 16] = [
    0x05, 0x70, 0x20, 0x18, 0x18, 0x94, 0x9a, 0x78, 0x56, 0x34, 0x12, 0x40, 0x00, 0x97, 0xf7, 0x66,
];

/// The rows of a listing without its heading.
fn listed_rows(output: Output) -> Vec<String> {
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let rows = text.lines().filter(|line| line.starts_with("FO "));
    rows.map(str::to_owned).collect()
}

/// #1347: without a base the decoder did not get the bytes before `--address`.
#[test]
fn an_address_and_an_offset_of_a_raw_file_give_the_same_rows() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let wide = [0xc2, 0x20, 0xa9, 0x34, 0x12, 0xea];
    for (image, plugin, given, offset, expected) in [
        (
            &MOVL_BUNDLE[..],
            "ia64/ia64",
            "1",
            "5",
            "X movl r2=0x123456789abcdef0 ;;",
        ),
        (&wide, "w65816/w65816", "2", "2", "LDA #$1234 ; M16 by REP"),
    ] {
        fs::write(root.join("sample"), image).unwrap();
        for base in [&[][..], &["--base", "0"]] {
            let rows = |position: [&str; 2]| {
                let mut options = position.to_vec();
                options.extend(["--contribution", "decoder"]);
                options.extend(base);
                if plugin.starts_with("w65816") {
                    options.extend(["--arch", "w65816.w65816"]);
                }
                listed_rows(decode_sample(root, plugin, &options))
            };
            let by_address = rows(["--address", given]);
            assert!(by_address[0].contains(expected), "{by_address:#?}");
            assert_eq!(by_address, rows(["--offset", offset]));
        }
    }
}

/// #1377: the address of a slot was read as the address of a byte.
#[test]
fn the_offset_and_the_address_of_a_slot_give_its_row_again() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // Three instructions, and two with a `movl`.
    let three = isa_images::IA64[..16].to_vec();
    for image in [three, MOVL_BUNDLE.to_vec()] {
        fs::write(root.join("sample"), image).unwrap();
        let run = |offset: &str, address: &str| {
            let options = ["--offset", offset, "--address", address, "--json"];
            let json = report(&decode_sample(root, "ia64/ia64", &options));
            json["instructions"].as_array().unwrap().clone()
        };
        let rows = run("0", "401010");
        assert!(rows.len() >= 2, "{rows:?}");
        for (index, row) in rows.iter().enumerate() {
            let number = |field: &str| -> u64 { row[field].as_str().unwrap().parse().unwrap() };
            assert_eq!(number("address"), 0x40_1010 + index as u64);
            let again = run(
                &format!("{:x}", number("offset")),
                &format!("{:x}", number("address")),
            );
            assert_eq!(again, rows[index..], "{row}");
        }
    }
}

/// #1378: the message asked for a decoder that the value names.
#[test]
fn an_unknown_profile_names_the_profiles_of_its_decoder() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("sample"), [0; 16]).unwrap();
    for (plugin, profile, expected) in [
        (
            "mips/mips",
            "mips.mips16.mips32r2",
            "--cpu mips.mips16.mips32r2 is not a profile of mips.mips16; \
             its profiles are mips.mips16.32, mips.mips16.64",
        ),
        (
            "z80/z80",
            "z80.z80.z80y",
            "--cpu z80.z80.z80y is not a profile of z80.z80; its profiles are z80.z80.",
        ),
        (
            "mips/mips",
            "mips.none.32",
            "MIPS declares the decoders mips, mips16, micromips; \
             name one with --contribution decoder:ID",
        ),
    ] {
        let refused = refusal(&decode_sample(root, plugin, &["--cpu", profile]));
        assert!(refused.contains(expected), "{refused}");
    }
    // The name wins over the decoder that the header of the file selects.
    let header = isa_images::Header {
        machine: 8,
        wide: false,
        big: true,
        flags: 0,
    };
    fs::write(root.join("sample"), isa_images::elf(header, &[0; 16])).unwrap();
    let options = ["--cpu", "mips.mips16.mips32r2"];
    let refused = refusal(&decode_sample(root, "mips/mips", &options));
    assert!(
        refused.contains("is not a profile of mips.mips16;"),
        "{refused}"
    );
}

#[test]
fn raw_65816_and_spc700_images_decode_headless() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let image = [
        0xa9, 0x34, 0xc2, 0x20, 0xa9, 0x34, 0x12, 0x22, 0x56, 0x34, 0x12, 0x80, 0xf3, 0x5c,
    ];
    fs::write(root.join("code.bin"), image).unwrap();
    fs::write(root.join("sound.bin"), [0x3f, 0, 0x12, 0x01, 0x2f, 0xfa]).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/w65816/w65816.hxe");
    for (options, file, expected) in [
        (
            &["--base", "8000", "--arch", "w65816.w65816"][..],
            "code.bin",
            "Decoder: WDC 65C816 (w65816.w65816), 24-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 008000  A934      LDA #$34 ; M8\n\
             FO 0000000000000002 008002  C220      REP #$20\n\
             FO 0000000000000004 008004  A93412    LDA #$1234 ; M16 by REP\n\
             FO 0000000000000007 008007  22563412  JSL $123456  -> call 123456\n\
             FO 000000000000000B 00800B  80F3      BRA $8000  -> jump 008000\n\
             FO 000000000000000D 00800D  5C        #TRUNC\n",
        ),
        // A listing that starts behind REP has the same row.
        (
            &["--base", "8000", "--offset", "4", "--arch", "w65816.w65816"],
            "code.bin",
            "Profile: the decoder's default\n\
             FO 0000000000000004 008004  A93412    LDA #$1234 ; M16 by REP\n",
        ),
        (
            &["--base", "C08000", "--cpu", "w65816.w65816.m16x16"],
            "code.bin",
            "Profile: M16 X16 (w65816.w65816.m16x16)\n\
             FO 0000000000000000 C08000  A934C2    LDA #$C234 ; M16\n\
             FO 0000000000000003 C08003  20A934    JSR $34A9  -> call C034A9\n",
        ),
        (
            &["--base", "200", "--arch", "w65816.spc700"],
            "sound.bin",
            "Decoder: Sony SPC700 (w65816.spc700), 16-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 0200  3F0012  CALL !$1200  -> call 1200\n\
             FO 0000000000000003 0203  01      TCALL 0  -> vector FFDE\n\
             FO 0000000000000004 0204  2FFA    BRA $0200  -> jump 0200\n",
        ),
    ] {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder"]);
        arguments.extend(options);
        arguments.push(file);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
}

#[test]
fn msp430_images_and_elf_files_decode_headless_with_the_processor() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // At C000h: a call, a `CALLA` of the MSP430X, a jump to itself, a return,
    // a read and a write of the RAM and a cut instruction.
    let image = [
        0xb0, 0x12, 0x0a, 0xc0, 0xb0, 0x13, 0x0a, 0xc0, 0xff, 0x3f, 0x30, 0x41, 0x15, 0x42, 0, 2,
        0x82, 0x43, 0x1e, 2, 0xb0,
    ];
    fs::write(root.join("fw.bin"), image).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/msp430/msp430.hxe");
    let plugin = plugin.to_str().unwrap();
    let decode = |options: &[&str], file: &str| {
        let mut arguments = vec!["--run-extension", plugin, "--contribution", "decoder"];
        arguments.extend(options);
        arguments.push(file);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let rows = |calla: &str| {
        format!(
            "FO 0000000000000000 0C000  B0120AC0          CALL #0C00Ah  -> call 0C00A\n\
             FO 0000000000000004 0C004  B0130AC0          {calla}\n\
             FO 0000000000000008 0C008  FF3F              JMP 0C008h  -> jump 0C008\n\
             FO 000000000000000A 0C00A  3041              RET\n\
             FO 000000000000000C 0C00C  15420002          MOV &0200h,R5  -> read 00200\n\
             FO 0000000000000010 0C010  82431E02          CLR &021Eh  -> write 0021E\n\
             FO 0000000000000014 0C014  B0                #TRUNC\n"
        )
    };
    let base = rows("#UNK ; MSP430X");
    let extended = rows("CALLA #0C00Ah  -> call 0C00A");
    for (options, profile, expected) in [
        (
            &["--base", "C000", "--arch", "msp430.msp430"][..],
            "Profile: the decoder's default\n",
            &base,
        ),
        (
            &["--base", "C000", "--cpu", "msp430.msp430.msp430"],
            "(msp430.msp430.msp430)\n",
            &base,
        ),
        (
            &["--base", "C000", "--cpu", "msp430.msp430.msp430x"],
            "(msp430.msp430.msp430x)\n",
            &extended,
        ),
    ] {
        let listing = decode(options, "fw.bin");
        let decoder = "Decoder: TI MSP430 (msp430.msp430), 20-bit addresses\n";
        assert!(listing.contains(decoder), "{listing}");
        let expected = format!("{profile}{expected}");
        assert!(listing.contains(&expected), "{expected}\n{listing}");
    }
    // An ELF file of the machine 105 chooses the decoder itself, and its flags
    // the processor: a `CALLA` and two returns.
    let code = [0xb1, 0x13, 0x06, 0x01, 0x30, 0x41, 0x30, 0x41];
    for (flags, profile, calla) in [
        (
            11,
            "(msp430.msp430.msp430), from the file's header\n",
            "  #UNK ; MSP430X\n",
        ),
        (
            45,
            "(msp430.msp430.msp430x), from the file's header\n",
            "  CALLA #10106h  -> call 10106\n",
        ),
    ] {
        let header = images::Header {
            machine: 105,
            wide: false,
            big: false,
            flags,
        };
        fs::write(root.join("app.elf"), images::elf(header, &code)).unwrap();
        let listing = decode(&["--entry", "--count", "3"], "app.elf");
        for expected in [profile, calla, "  RET\n"] {
            assert!(listing.contains(expected), "{expected}\n{listing}");
        }
    }
}

#[test]
fn a_pic_image_decodes_headless_with_addresses_in_words() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let words =
        |words: &[u16]| -> Vec<u8> { words.iter().flat_map(|word| word.to_le_bytes()).collect() };
    // CALL 123h, GOTO 0 and GOTO 2, the last one also read as data.
    fs::write(root.join("mid.hex"), words(&[0x2123, 0x2800, 0x2802, 2])).unwrap();
    // A two-word GOTO, a two-word CALL, BRA and a GOTO without its second word.
    let pic18 = [0xef03, 0xf000, 0x0000, 0xec00, 0xf001, 0xd7fa, 0xef03];
    fs::write(root.join("p18.bin"), words(&pic18)).unwrap();
    // A skip as the last instruction of 256 bytes, in front of a two-word one:
    // 63 MOVFF, BTFSS and GOTO.
    let mut skip = [0xc123, 0xf456].repeat(63);
    skip.extend([0xa080, 0xef00, 0xf000]);
    fs::write(root.join("skip.bin"), words(&skip)).unwrap();
    // An image of code at 10100h, which its header does not cover.
    let header = isa_images::Header {
        machine: 204,
        wide: false,
        big: false,
        flags: 0,
    };
    let mut image = isa_images::elf(header, &[0; 16]);
    image.extend([0; 8]);
    fs::write(root.join("pic.elf"), image).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/pic/pic.hxe");
    // A copy that claims the image for p16, and whose p18 counts bytes.
    let artifact = fs::read(&plugin).unwrap();
    let manifest = Artifact::parse(&artifact)
        .unwrap()
        .manifest()
        .replace("unit=p16:2\n", "machine=p16:elf:204\nunit=p16:2\n")
        .replace("unit=p18:2:1\n", "");
    fs::write(root.join("mixed.hxe"), repack(&manifest, &artifact)).unwrap();
    let arguments = ["--run-extension", "mixed.hxe", "--contribution"];
    let mut arguments = arguments.to_vec();
    arguments.extend([
        "decoder:p18",
        "--offset",
        ".10104",
        "--count",
        "1",
        "pic.elf",
    ]);
    let output = invoke(root, &arguments);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("FO 0000000000000104 10104  "), "{text}");
    for (options, file, expected) in [
        // Bytes without an address show their offset, and code shows words.
        (
            &["--arch", "pic.p18", "--offset", "110", "--count", "2"][..],
            "pic.elf",
            "FO 0000000000000112 00112  ",
        ),
        (
            &["--arch", "pic.p18", "--offset", ".8082", "--count", "1"],
            "pic.elf",
            "FO 0000000000000104 08082  ",
        ),
        (
            &["--arch", "pic.p16"][..],
            "mid.hex",
            "Decoder: PIC10/12/16 (pic.p16), 15-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 0000  2321  CALL 123h ;PCLATH  -> call 0123\n\
             FO 0000000000000002 0001  0028  GOTO 0 ;PCLATH  -> jump 0000\n\
             FO 0000000000000004 0002  0228  GOTO 2 ;PCLATH  -> jump 0002\n",
        ),
        // The base and the address count words.
        (
            &["--arch", "pic.p16", "--base", "800", "--address", "801"],
            "mid.hex",
            "FO 0000000000000002 0801  0028  GOTO 800h ;PCLATH  -> jump 0800\n\
             FO 0000000000000004 0802  0228  GOTO 802h ;PCLATH  -> jump 0802\n",
        ),
        (
            &["--arch", "pic.p16", "--address", "2", "--references"],
            "mid.hex",
            "References to 0002:\n\
             FO 0000000000000004 0002  0228  Branch\n\
             End: the end of the file\n",
        ),
        (
            &["--arch", "pic.p18"],
            "p18.bin",
            "Decoder: PIC18 (pic.p18), 20-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 00000  03EF00F0      GOTO 3  -> jump 00003\n\
             FO 0000000000000004 00002  0000          NOP\n\
             FO 0000000000000006 00003  00EC01F0      CALL 100h  -> call 00100\n\
             FO 000000000000000A 00005  FAD7          BRA 0  -> jump 00000\n\
             FO 000000000000000C 00006  03EF          #TRUNC\n\
             End: the end of the file\n",
        ),
        // A skip sees both words behind it at the end of a batch.
        (
            &["--arch", "pic.p18", "--count", "66"],
            "skip.bin",
            "BTFSS 80h,0,ACCESS  -> branch 00081\n",
        ),
        // A dotted --offset counts words.
        (
            &["--arch", "pic.p16", "--offset", ".2", "--count", "1"],
            "mid.hex",
            "FO 0000000000000004 0002  0228  GOTO 2 ;PCLATH  -> jump 0002\n",
        ),
        // The name of a profile has the name of its decoder.
        (
            &["--cpu", "pic.p18.extended", "--offset", "2", "--count", "1"],
            "p18.bin",
            "FO 0000000000000002 00001  00F0          NOP\n",
        ),
    ] {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder"]);
        arguments.extend(options);
        arguments.push(file);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{options:?}: {output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    // Without a name both decoders are possible.
    let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
    arguments.extend(["--contribution", "decoder", "p18.bin"]);
    let output = invoke(root, &arguments);
    assert!(!output.status.success());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("declares the decoders p16, p18"), "{text}");
}

#[test]
fn a_raw_pdp11_image_decodes_headless_with_the_chosen_processor() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // 001000: a call of 001014, two instructions of the HALT mode, a
    // multiplication, the return and half a word.
    let image = [
        0xf7, 9, 8, 0, 0x0a, 0, 0x10, 0, 0x17, 0x70, 2, 0, 0x87, 0, 0x87,
    ];
    fs::write(root.join("demo.bin"), image).unwrap();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/pdp11/pdp11.hxe");
    for (options, expected) in [
        (
            &["--arch", "pdp11.pdp"][..],
            "Decoder: DEC PDP-11 (pdp11.pdp), 16-bit addresses\n\
             Profile: the decoder's default\n\
             FO 0000000000000000 0200  F7090800      JSR PC,001014  -> call 020C\n\
             FO 0000000000000004 0204  0A00          #UD ; START is not in this profile\n\
             FO 0000000000000006 0206  1000          #UD ; RSEL is not in this profile\n\
             FO 0000000000000008 0208  17700200      MUL #2,R0\n\
             FO 000000000000000C 020C  8700          RTS PC\n\
             FO 000000000000000E 020E  87            #TRUNC\n",
        ),
        (
            &["--arch", "pdp11.pdp", "--cpu", "pdp11.pdp.vm2"],
            "Profile: K1801VM2 (pdp11.pdp.vm2)\n\
             FO 0000000000000000 0200  F7090800      JSR PC,001014  -> call 020C\n\
             FO 0000000000000004 0204  0A00          START\n\
             FO 0000000000000006 0206  1000          RSEL\n\
             FO 0000000000000008 0208  17700200      MUL #2,R0\n",
        ),
        // The name of a profile has the name of its decoder.
        (
            &["--cpu", "pdp11.pdp.vm1"],
            "Profile: K1801VM1 (pdp11.pdp.vm1)\n\
             FO 0000000000000000 0200  F7090800      JSR PC,001014  -> call 020C\n\
             FO 0000000000000004 0204  0A00          START\n\
             FO 0000000000000006 0206  1000          #UD ; RSEL is not in this profile\n\
             FO 0000000000000008 0208  17700200      #UD ; MUL is not in this profile\n",
        ),
        (
            &["--arch", "pdp11.pdphex"],
            "FO 0000000000000000 0200  F7090800      JSR PC,0x020C  -> call 020C\n",
        ),
    ] {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder", "--base", "200"]);
        arguments.extend(options);
        arguments.push("demo.bin");
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.contains(expected), "{expected}\n{text}");
    }
    // The kind of each target and its address, in hexadecimal.
    let words = [
        0x0101_u16, 0x02ff, 0x87ff, 0x7e01, 0x005f, 0x0200, // BR BNE BCS SOB JMP
        0x17df, 0x0200, 0x0200, 0x0a37, 0xffea, 0x0bf7, 0xffe6, // MOV CLR TST
        0x007f, 0xffe2, 0x1fc0, 0xffde, 0x1c40, 0x0200, // JMP MOV MOV
        0x0073, 0x0200, 0x0a17, 0x0200, 0x0a1f, 0x0200, // JMP CLR CLR
        0xf51f, 0x0200, 0xf11f, 0x0200, // LDF CLRF
        0xf15f, 0x0200, // TSTF
    ];
    let code: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    fs::write(root.join("targets.bin"), code).unwrap();
    let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
    arguments.extend(["--contribution", "decoder", "--base", "200"]);
    arguments.extend(["--arch", "pdp11.pdp", "--count", "17", "targets.bin"]);
    let output = invoke(root, &arguments);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let rows: Vec<String> = text
        .lines()
        .filter(|line| line.starts_with("FO "))
        // Behind the offset, the address and the bytes.
        .map(|line| {
            line.split_whitespace()
                .skip(4)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(
        rows,
        [
            "BR 001004 -> jump 0204",
            "BNE 001002 -> branch 0202",
            "BCS 001004 -> branch 0204",
            "SOB R0,001006 -> branch 0206",
            "JMP @#001000 -> jump 0200",
            "MOV @#001000,@#001000 -> read 0200, write 0200",
            "CLR 001000 -> write 0200",
            "TST 001000 -> read 0200",
            "JMP @001000 -> vector 0200",
            "MOV @001000,R0 -> read 0200",
            "MOV 1000(R1),R0",
            "JMP 1000(R3)",
            "CLR #1000",
            "CLR @#001000 -> write 0200",
            "LDF @#001000,AC0 -> read 0200",
            "CLRF @#001000 -> write 0200",
            "TSTF @#001000 -> read 0200",
        ],
        "{text}"
    );
    // Without a name both decoders are possible.
    let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
    arguments.extend(["--contribution", "decoder", "--base", "200", "demo.bin"]);
    let output = invoke(root, &arguments);
    assert!(!output.status.success());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("declares the decoders pdp, pdphex"), "{text}");
}

#[test]
fn superh_files_decode_headless_with_the_processor_of_the_header() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/superh/superh.hxe");
    let plugin = plugin.to_str().unwrap();
    let code = images::ELF_CODE;
    let function = code + images::SUPERH_FUNCTION;
    for (flags, heading) in [
        (
            images::EF_SH4A,
            "Profile: SH-4A (superh.superh.sh4a), from the file's header\n",
        ),
        (
            images::EF_SH4,
            "Profile: SH-4 (superh.superh.sh4), from the file's header\n",
        ),
    ] {
        let header = images::Header {
            machine: images::EM_SH,
            wide: false,
            big: false,
            flags,
        };
        let image = images::elf(header, &images::SUPERH);
        fs::write(root.join("sample"), image).unwrap();
        let output = invoke(
            root,
            &[
                "--run-extension",
                plugin,
                "--contribution",
                "decoder",
                "--entry",
                "--count",
                "18",
                "sample",
            ],
        );
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        for row in [
            heading,
            "  sts.l pr,@-r15\n",
            &format!("  bsr {function:#x}  -> call {function:016X}\n"),
            &format!("  bra {code:#x}  -> jump {code:016X}\n"),
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
        assert_eq!(
            listing.contains("movua.l @r4+,r0"),
            flags == images::EF_SH4A
        );
    }
}

#[test]
fn alpha_files_decode_headless_with_the_newest_processor() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/alpha/alpha.hxe");
    let plugin = plugin.to_str().unwrap();
    let image = images::pe(images::PE_ALPHA64, true, &images::ALPHA);
    fs::write(root.join("sample"), image).unwrap();
    let code = images::PE_CODE;
    let function = code + images::ALPHA_FUNCTION;
    for (cpu, heading, count) in [
        (
            None,
            "Profile: 21264A, all extensions (alpha.alpha.ev67), from the file's header\n",
            "  ctpop t1,t2\n",
        ),
        (
            Some("alpha.alpha.ev4"),
            "Profile: 21064 to 21164, no extensions (alpha.alpha.ev4)\n",
            "0306E273",
        ),
    ] {
        let mut arguments = vec!["--run-extension", plugin, "--contribution", "decoder"];
        if let Some(cpu) = cpu {
            arguments.extend(["--cpu", cpu]);
        }
        arguments.extend(["--entry", "--count", "20", "sample"]);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        for row in [
            heading,
            "  lda sp,-16(sp)\n",
            &format!("  bsr ra,{function:#x}  -> call {function:016X}\n"),
            &format!("  beq v0,{code:#x}  -> branch {code:016X}\n"),
            &format!("  jsr ra,(t12),{code:#x}\n"),
            &format!("  br {code:#x}  -> jump {code:016X}\n"),
            count,
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
        assert_eq!(listing.contains("ctpop"), cpu.is_none());
    }
}

#[test]
fn an_ebpf_object_decodes_headless_with_the_byte_order_of_its_header() {
    use isa_images as images;
    use object_images as objects;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/ebpf/ebpf.hxe");
    for big in [false, true] {
        let code = if big {
            images::ebpf_big(&images::EBPF)
        } else {
            images::EBPF.to_vec()
        };
        let object = objects::Object {
            machine: images::EM_BPF,
            wide: true,
            big,
            flags: 0,
        };
        let section = objects::Section {
            name: "xdp",
            code: &code,
            relocated: &[8],
        };
        fs::write(root.join("sample"), objects::elf_object(object, &[section])).unwrap();
        let plugin = plugin.to_str().unwrap();
        let mut arguments = vec!["--run-extension", plugin, "--contribution", "decoder"];
        arguments.extend(["--offset", "0x40", "--count", "14", "sample"]);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        for row in [
            "Profile: version 4 (RFC 9669) (ebpf.ebpf.v4), from the file's header\n",
            "  r1 = map_by_fd(0x3)\n",
            "  if r2 == 0x0 goto 0x88  -> branch 0000000000000088\n",
            "  call 0x1\n",
            "  call 0x98  -> call 0000000000000098\n",
            "  goto 0x58  -> jump 0000000000000058\n",
            "  r0 = 0x1122334455667788 ll\n",
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
    }
}

/// #1492: the listing takes the address of Code at each border of a segment.
#[test]
fn the_headless_rows_have_the_addresses_of_each_segment() {
    use isa_images as images;

    // Pairs of jumps to themselves: in front of the segments, in each of the
    // two, and behind them.
    for (machine, plugin, decoder, jump, unit, digits) in [
        (
            images::EM_RISCV,
            "riscv/riscv",
            "decoder",
            &[0x6f_u8, 0, 0, 0][..],
            1,
            16,
        ),
        (204, "pic/pic", "decoder:p18", &[0xff, 0xd7], 2, 5),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let header = images::Header {
            machine,
            wide: false,
            big: false,
            flags: 0,
        };
        let step = jump.len() as u32;
        let mut image = images::elf(header, &jump.repeat(8));
        let mut put = |at: usize, value: u32| {
            image[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        for (at, offset, address) in [
            (52, 0x100 + 2 * step, 0x10200),
            (84, 0x100 + 4 * step, 0x20400),
        ] {
            let size = 2 * step;
            let fields = [1, offset, address, address, size, size, 5, 1];
            for (index, value) in fields.into_iter().enumerate() {
                put(at + 4 * index, value);
            }
        }
        // The number of program headers.
        image[44] = 2;
        fs::write(root.join("sample"), image).unwrap();

        // A row without an address has its file offset, which counts bytes.
        let expected: Vec<u32> = [0x100, 0x10200 / unit, 0x20400 / unit, 0x100 + 6 * step]
            .into_iter()
            .zip([step, step / unit, step / unit, step])
            .flat_map(|(first, step)| [first, first + step])
            .collect();
        let run = |options: &[&str]| {
            let mut arguments = vec!["--contribution", decoder];
            arguments.extend(options);
            decode_sample(root, plugin, &arguments)
        };
        let options = ["--offset", "0x100", "--count", "9", "--json"];
        let json = report(&run(&options));
        let shown: Vec<u32> = json["instructions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                assert_eq!(row["address"], row["targets"][0]["address"], "{row}");
                row["address"].as_str().unwrap().parse().unwrap()
            })
            .collect();
        assert_eq!(shown, expected, "{plugin}");
        assert_eq!(json["end"], "file");

        // The text has the same, also from the last row of a segment on.
        let start = format!("{:#x}", 0x100 + 3 * step);
        let output = run(&["--offset", &start, "--count", "2"]);
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        for address in &expected[3..5] {
            let target = format!("-> jump {address:0digits$X}\n");
            assert!(listing.contains(&target), "{target}: {listing}");
            assert!(
                listing.contains(&format!(" {address:0digits$X}  ")),
                "{listing}"
            );
        }
    }
}

/// The arguments that run the decoder of an official extension on `sample`.
fn decode_sample(root: &Path, name: &str, options: &[&str]) -> Output {
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../plugins/{name}.hxe"));
    let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
    if !options.contains(&"--contribution") {
        arguments.extend(["--contribution", "decoder"]);
    }
    arguments.extend(options);
    arguments.push("sample");
    invoke(root, &arguments)
}

#[test]
fn the_rows_of_an_object_file_have_the_targets_of_its_relocations() {
    use object_images::{Object, Relocation, Section, Symbol, linked_object};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let function = [
        0xb7, 0, 0, 0, 0, 0, 0, 0, // r0 = 0x0
        0x95, 0, 0, 0, 0, 0, 0, 0, // exit
    ];
    // Three calls whose bytes lead to themselves, and one without a
    // relocation.
    let mut program = [0x85, 0x10, 0, 0, 0xff, 0xff, 0xff, 0xff].repeat(3);
    program.extend([0x85, 0x10, 0, 0, 0, 0, 0, 0]);
    program.extend([0x95, 0, 0, 0, 0, 0, 0, 0]);
    let object = Object {
        machine: isa_images::EM_BPF,
        wide: true,
        big: false,
        flags: 0,
    };
    let link = |site, kind, symbol| Relocation {
        section: 1,
        site,
        kind,
        symbol,
        addend: None,
    };
    let symbol = |name, kind, section| Symbol {
        name,
        kind,
        other: 0,
        section,
        value: 0,
    };
    let section = |name, code| Section {
        name,
        code,
        relocated: &[],
    };
    let image = linked_object(
        object,
        &[section(".text", &function), section("prog", &program)],
        // The last type is unknown.
        &[link(0, 10, 1), link(8, 10, 2), link(16, 0x70, 1)],
        &[symbol(b"f", 0x12, 1), symbol(b"ext", 0x10, 0)],
    );
    fs::write(root.join("sample"), image).unwrap();

    let options = ["--offset", "0x50", "--count", "4"];
    let output = decode_sample(root, "ebpf/ebpf", &options);
    assert!(output.status.success(), "{output:?}");
    let listing = String::from_utf8(output.stdout).unwrap();
    let rows: Vec<&str> = listing
        .lines()
        .filter_map(|line| line.strip_prefix("FO "))
        .map(|line| line.rsplit_once("FFFFFFFF").map_or(line, |(_, text)| text))
        .map(str::trim)
        .collect();
    assert_eq!(
        rows[..3],
        [
            "call 0x40  -> call 0000000000000040",
            "call ext",
            "call 0x60",
        ]
    );
    assert!(rows[3].ends_with("call 0x70  -> call 0000000000000070"));
    let json = report(&decode_sample(
        root,
        "ebpf/ebpf",
        &["--offset", "0x50", "--count", "3", "--json"],
    ));
    let rows = &json["instructions"];
    assert_eq!(
        rows[0]["targets"],
        serde_json::json!([{ "kind": "call", "address": "64" }])
    );
    assert_eq!(rows[0].get("external"), None);
    assert_eq!(rows[1]["text"], "call ext");
    assert_eq!(rows[1]["external"], "ext");
    for row in [&rows[1], &rows[2]] {
        assert_eq!(row["targets"], serde_json::json!([]));
    }
    // The operand still covers the target in the text.
    let operand = &rows[0]["operands"][1];
    assert_eq!((&operand["start"], &operand["end"]), (&5.into(), &9.into()));

    // The search takes a file offset and finds what F6 finds.
    let output = decode_sample(root, "ebpf/ebpf", &["--offset", "0x40", "--references"]);
    assert!(output.status.success(), "{output:?}");
    let listing = String::from_utf8(output.stdout).unwrap();
    assert!(
        listing.ends_with(
            "References to 0000000000000040:\n\
             FO 0000000000000050 0000000000000050  85100000FFFFFFFF  Branch\n\
             End: the end of the file\n"
        ),
        "{listing}"
    );
    // An address of its own is not the one that the relocations count from.
    let given = ["--offset", "0x50", "--address", "0x1000", "--count", "1"];
    let output = decode_sample(root, "ebpf/ebpf", &given);
    let listing = String::from_utf8(output.stdout).unwrap();
    assert!(listing.contains("call 0x1000  -> call"), "{listing}");
    let given = ["--offset", "0x50", "--address", "0x1000", "--references"];
    let refused = refusal(&decode_sample(root, "ebpf/ebpf", &given));
    assert!(
        refused.contains("--references needs an address that the file or its map has"),
        "{refused}"
    );
}

#[test]
fn an_entry_listing_follows_a_descriptor_or_says_why_it_cannot() {
    use descriptor_images::{CODE, DATA, descriptor, pe};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let run = |code, options: &[&str]| {
        fs::write(root.join("sample"), pe(DATA, &descriptor(code, false))).unwrap();
        decode_sample(root, "ia64/ia64", options)
    };
    let options = ["--entry", "--count", "3"];
    let json = ["--entry", "--count", "3", "--json"];
    let output = run(CODE + 0x10, &options);
    assert!(output.status.success(), "{output:?}");
    let listing = String::from_utf8(output.stdout).unwrap();
    assert!(
        listing.contains("FO 0000000000000210 0000000000401010  "),
        "{listing}"
    );
    let rows = report(&run(CODE + 0x10, &json));
    assert!(rows.to_string().contains(&(CODE + 0x10).to_string()));

    let reason = "invalid --entry: the function descriptor of the entry point names data";
    for options in [&options[..], &json] {
        let refused = refusal(&run(DATA, options));
        assert!(refused.contains(reason), "{refused}");
    }
}

#[test]
fn a_reference_in_the_data_of_an_ia64_image_has_its_own_address() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // Pointers at bytes 8 of two blocks of 16, and their relocations.
    let mut code = images::IA64.to_vec();
    let function = images::PE_CODE + images::IA64_FUNCTION;
    let (first, second) = (0xa8, 0xb8);
    code.resize(0xc0, 0);
    code[first..first + 8].copy_from_slice(&function.to_le_bytes());
    let place = images::PE_CODE + first as u64;
    code[second..second + 8].copy_from_slice(&place.to_le_bytes());
    for value in [0x1000_u32, 12] {
        code.extend(value.to_le_bytes());
    }
    for at in [first, second] {
        code.extend((0xa000 | at as u16).to_le_bytes());
    }
    let mut image = images::pe(images::PE_IA64, true, &code);
    // The directory of base relocations.
    image[0xf0..0xf4].copy_from_slice(&0x10c0_u32.to_le_bytes());
    image[0xf4..0xf8].copy_from_slice(&12_u32.to_le_bytes());
    fs::write(root.join("sample"), image).unwrap();

    let text = |address: u64| {
        let address = format!("{address:x}");
        let options = ["--address", &address, "--references"];
        let output = decode_sample(root, "ia64/ia64", &options);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let listing = text(function);
    // The call is in the last slot of its bundle.
    assert!(listing.contains("  Branch\n"), "{listing}");
    assert!(
        listing.contains(
            "FO 00000000000002A8 00000000004010A8  6010400000000000  Relocated pointer\n"
        ),
        "{listing}"
    );
    let listing = text(place);
    assert!(
        listing.ends_with(
            "References to 00000000004010A8:\n\
             FO 00000000000002B8 00000000004010B8  A810400000000000  Relocated pointer\n\
             End: the end of the file\n"
        ),
        "{listing}"
    );
    let address = format!("{place:x}");
    let options = ["--address", &address, "--references", "--json"];
    let json = report(&decode_sample(root, "ia64/ia64", &options));
    let row = &json["references"]["rows"][0];
    assert_eq!(row["address"], (images::PE_CODE + 0xb8).to_string());
}

#[test]
fn s390_files_decode_headless_with_the_profile_of_their_header() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/s390/s390.hxe");
    for (wide, profile, lg) in [
        (false, "ESA/390 (s390.s390.esa)", "E340F0A00004"),
        (
            true,
            "z/Architecture, z17 (s390.s390.z17)",
            "  lg %r4,160(%r15)\n",
        ),
    ] {
        let header = images::Header {
            machine: images::EM_S390,
            wide,
            big: true,
            flags: 0,
        };
        fs::write(root.join("sample"), images::elf(header, &images::S390)).unwrap();
        let plugin = plugin.to_str().unwrap();
        let mut arguments = vec!["--run-extension", plugin, "--contribution", "decoder"];
        arguments.extend(["--entry", "--count", "16", "sample"]);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        let heading = format!("Profile: {profile}, from the file's header\n");
        for row in [
            &heading[..],
            "0000000000010100  A728000A",
            "  brasl %r14,0x10124  -> call 0000000000010124\n",
            "  je 0x10124  -> branch 0000000000010124\n",
            "  j 0x10100  -> jump 0000000000010100\n",
            "  mvc 0(16,%r2),8(%r4)\n",
            lg,
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
        assert_eq!(listing.contains("lg %r4"), wide);
    }
}

#[test]
fn sparc_files_decode_headless_with_the_profile_of_their_header() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/sparc/sparc.hxe");
    for (machine, wide, profile, mulx) in [
        (
            images::EM_SPARC,
            false,
            "SPARC V8 (sparc.sparc.v8)",
            "B04E0019",
        ),
        (
            images::EM_SPARC32PLUS,
            false,
            "SPARC V8+ (sparc.sparc.v8plus)",
            "  mulx %i0,%i1,%i0\n",
        ),
        (
            images::EM_SPARCV9,
            true,
            "SPARC V9 (sparc.sparc.v9)",
            "  mulx %i0,%i1,%i0\n",
        ),
    ] {
        let header = images::Header {
            machine,
            wide,
            big: true,
            flags: 0,
        };
        fs::write(root.join("sample"), images::elf(header, &images::SPARC)).unwrap();
        let plugin = plugin.to_str().unwrap();
        let mut arguments = vec!["--run-extension", plugin, "--contribution", "decoder"];
        arguments.extend(["--entry", "--count", "16", "sample"]);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        let heading = format!("Profile: {profile}, from the file's header\n");
        for row in [
            &heading[..],
            "0000000000010100  4000000A",
            "  call 0x10128  -> call 0000000000010128\n",
            "  mov 5,%o0 ; delay slot\n",
            "  bne,a 0x10100  -> branch 0000000000010100\n",
            "  inc %o0 ; delay slot (conditional)\n",
            "  b,a 0x10100  -> jump 0000000000010100\n",
            "  sethi %hi(0x12345400),%g1\n",
            mulx,
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
        assert_eq!(listing.contains("mulx"), machine != images::EM_SPARC);
    }
}

#[test]
fn powerpc_files_decode_headless() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let little = images::swapped(&images::PPC, 4);
    let elf = |machine, wide, big, flags| {
        let header = images::Header {
            machine,
            wide,
            big,
            flags,
        };
        images::elf(header, if big { &images::PPC } else { &little })
    };
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/ppc/ppc.hxe");
    for (file, image, profile, base, rows) in [
        (
            "elf32",
            elf(images::EM_PPC, false, true, 0),
            "32-bit PowerPC with AltiVec (G4) (ppc.ppc.g4)",
            0x1_0100,
            ["48000015", "  vxor v2,v2,v2\n", "  li r3,1\n"],
        ),
        (
            "elf64",
            elf(images::EM_PPC64, true, false, 2),
            "Power ISA 3.1 (POWER10) (ppc.ppc.power10)",
            0x1_0100,
            ["15000048", "  ld r4,8(r1)\n", "  pli r3,1\n"],
        ),
        (
            "pe",
            images::pe(images::PE_PPC[0], false, &little),
            "32-bit PowerPC (601 to 750) (ppc.ppc.ppc32)",
            0x40_1000,
            ["15000048", "  mflr r0\n", "  li r3,1\n"],
        ),
    ] {
        fs::write(root.join(file), image).unwrap();
        let output = invoke(
            root,
            &[
                "--run-extension",
                plugin.to_str().unwrap(),
                "--contribution",
                "decoder",
                "--entry",
                "--count",
                "11",
                file,
            ],
        );
        assert!(output.status.success(), "{output:?}");
        let listing = String::from_utf8(output.stdout).unwrap();
        let heading = format!("Profile: {profile}, from the file's header\n");
        let call = format!("-> call {:016X}\n", base + images::PPC_FUNCTION);
        let branch = format!("-> branch {base:016X}\n");
        for row in [&heading[..], &call, &branch].iter().chain(&rows) {
            assert!(listing.contains(row), "{file} {row}: {listing}");
        }
    }
}

#[test]
fn m68k_files_and_raw_images_decode_headless() {
    use isa_images as images;

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/m68k/m68k.hxe");
    let decode = |file: &str, options: &[&str]| {
        let mut arguments = vec!["--run-extension", plugin.to_str().unwrap()];
        arguments.extend(["--contribution", "decoder"]);
        arguments.extend(options);
        arguments.push(file);
        let output = invoke(root, &arguments);
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let chk_row = |listing: &str| {
        let row = listing.lines().find(|line| line.contains("00010154  4F21"));
        row.unwrap_or_else(|| panic!("{listing}")).to_owned()
    };
    let entry = ["--entry", "--count", "29"];
    for (flags, heading, chk) in [
        (
            0,
            "Profile: 68040 (m68k.m68k.68040), from the file's header\n",
            "chk.l -(a1),d7",
        ),
        (
            images::EF_M68K_M68000,
            "Profile: 68000 and 68008 (m68k.m68k.68000), from the file's header\n",
            "#UNK",
        ),
        (
            images::EF_M68K_CPU32,
            "Profile: CPU32 (m68k.m68k.cpu32), from the file's header\n",
            "chk.l -(a1),d7",
        ),
    ] {
        let header = images::Header {
            machine: images::EM_68K,
            wide: false,
            big: true,
            flags,
        };
        let image = images::elf(header, &images::M68K);
        fs::write(root.join("sample"), image).unwrap();
        let listing = decode("sample", &entry);
        for row in [
            "Decoder: Motorola 680x0 (m68k.m68k), 32-bit addresses\n",
            heading,
            "  movem.l d0-d2/a0-a1,-(a7)\n",
            "  lea ($10150,pc),a0  -> read 00010150\n",
            "  dbf d0,$10110  -> branch 00010110\n",
            "  bsr.w $10128  -> call 00010128\n",
            "  jsr ($10140).l  -> call 00010140\n",
            "  jsr ($fc0000).l  -> call 00FC0000\n",
            "FO 0000000000000158 00010158  4EB90001",
            "  #TRUNC\n",
        ] {
            assert!(listing.contains(row), "{row}: {listing}");
        }
        assert!(chk_row(&listing).ends_with(chk), "{flags:x}: {listing}");
        // --cpu replaces the processor of the header.
        let options = [&entry[..], &["--cpu", "m68k.m68k.68020"]].concat();
        let listing = decode("sample", &options);
        assert!(listing.contains("Profile: 68020 with"), "{listing}");
        assert!(chk_row(&listing).ends_with("chk.l -(a1),d7"), "{listing}");
    }

    // The flags of a ColdFire file name the instruction set.
    let header = images::Header {
        machine: images::EM_68K,
        wide: false,
        big: true,
        flags: images::EF_M68K_CF_ISA_B,
    };
    let image = images::elf(header, &[0x71, 0x01, 0x61, 0x00, 0xff, 0xfc]);
    fs::write(root.join("sample"), image).unwrap();
    let listing = decode("sample", &["--entry", "--count", "2"]);
    for row in [
        "Profile: ColdFire ISA_B with MAC (m68k.m68k.isa-b), from the file's header\n",
        "  mvs.b d1,d0\n",
        "  bsr.w $10100  -> call 00010100\n",
    ] {
        assert!(listing.contains(row), "{row}: {listing}");
    }

    // The kind of each target. A jump through a table has none.
    fs::write(root.join("targets.bin"), images::M68K_TARGETS).unwrap();
    let options = ["--base", "1000", "--cpu", "m68k.m68k.68020"];
    let listing = decode("targets.bin", &options);
    for row in [
        "  bra.w $1038  -> jump 00001038\n",
        "  jmp ($1038).l  -> jump 00001038\n",
        "  jmp ($1038,pc)  -> jump 00001038\n",
        "  jmp ($1010,pc,d0.w)\n",
        "  move.l #$1,($1038).l  -> write 00001038\n",
        "  lea ($1038).l,a0  -> read 00001038\n",
        "  jmp ([$1038])  -> vector 00001038\n",
        "  fbeq.w $1038  -> branch 00001038\n",
        "  pbbs.w $1038  -> branch 00001038\n",
        "  jsr ([$1038,pc])  -> vector 00001038\n",
    ] {
        assert!(listing.contains(row), "{row}: {listing}");
    }

    // The three places that name the string.
    let header = images::Header {
        machine: images::EM_68K,
        wide: false,
        big: true,
        flags: 0,
    };
    fs::write(root.join("sample"), images::elf(header, &images::M68K)).unwrap();
    let references = decode("sample", &["--address", "10150", "--references"]);
    assert_eq!(references.matches("  Memory\n").count(), 3, "{references}");

    // A raw image at the base that the user gives, and at 0.
    fs::write(root.join("demo.bin"), images::M68K).unwrap();
    for (options, expected) in [
        (
            &["--base", "10100", "--arch", "m68k.m68k"][..],
            "  jsr ($10140).l  -> call 00010140\n",
        ),
        (
            &["--base", "10100", "--cpu", "m68k.m68k.68000"],
            "  lea ($10150,pc),a0  -> read 00010150\n",
        ),
        (
            &["--arch", "m68k.m68k", "--cpu", "m68k.m68k.cpu32"],
            "  lea ($50,pc),a0  -> read 00000050\n",
        ),
    ] {
        let options = [options, &["--count", "29"]].concat();
        let listing = decode("demo.bin", &options);
        assert!(listing.contains(expected), "{expected}: {listing}");
    }
}
