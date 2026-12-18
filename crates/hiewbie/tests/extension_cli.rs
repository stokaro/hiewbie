use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use hiewbie_core::extensions::{Artifact, MAX_ARTIFACT_BYTES, MAX_MODULE_BYTES, pack};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[path = "support/http_server.rs"]
mod http_server;

const NOP_ID: &str = "int3-to-nop";

fn invoke(directory: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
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
fn the_chip8_listing_runs_headless_and_its_decoder_is_not_a_headless_architecture() {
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

    // Code needs the editor's loaded extension; the command line says so.
    let error = refusal(&invoke(
        root,
        &["--disassemble", "--arch", "chip8-decoder.chip8", "demo.ch8"],
    ));
    assert!(
        error.contains("--arch chip8-decoder.chip8 is the decoder of an extension"),
        "{error}"
    );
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
    // The command reads the document; the pages and their edits need F8.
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
    // The command reads the document; the grid and its edits need the view.
    assert_eq!(fs::read(root.join("demo.pxt")).unwrap(), file);

    fs::write(root.join("other.bin"), b"plain bytes").unwrap();
    let json = report(&invoke(
        root,
        &["--run-extension", plugin, "--json", "other.bin"],
    ));
    assert_eq!(json["message"], "Not a PXT1 file", "{json}");
}
