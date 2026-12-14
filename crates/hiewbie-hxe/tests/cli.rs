//! Process-level acceptance for the public authoring tool. Fixtures are generated
//! here or reuse the repository's MIT-licensed example extension artifacts.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use hiewbie_core::extensions::{
    Artifact, MAX_ARTIFACT_BYTES, MAX_MANIFEST_BYTES, MAX_MODULE_BYTES, pack,
};
use serde_json::Value;

const HEADER: &[u8] = b"\0asm\x01\0\0\0";
const PLUGIN: &str = "hiewbie-extension 4\nkind=plugin\nid=fixture\nname=Fixture\nversion=1.2.3\ninput=window\nhelp=First line\nhelp=Second line\n";
const OPERATION: &str =
    "hiewbie-extension 4\nkind=operation\nid=fixture\nname=Fixture\noperation=invert-block\n";
const KEY_MAP: &str = "hiewbie-extension 4\nkind=key-map\nid=fixture\nname=Fixture\nmap=ab AB\n";

fn hxe() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hxe"))
}

fn run(command: &mut Command, code: i32) -> Output {
    let result = command.output().expect("start hxe");
    assert_eq!(
        result.status.code(),
        Some(code),
        "{command:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr),
    );
    result
}

fn json(command: &mut Command, code: i32) -> Value {
    let output = run(command, code);
    let document: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "expected one JSON document: {error}\n{}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    assert_eq!(document["output_schema"], 1);
    document
}

fn file(directory: &Path, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
    let path = directory.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn leb(mut value: usize, output: &mut Vec<u8>) {
    loop {
        let low = (value & 0x7f) as u8;
        value >>= 7;
        output.push(low | if value == 0 { 0 } else { 0x80 });
        if value == 0 {
            return;
        }
    }
}

fn section(id: u8, payload: &[u8], module: &mut Vec<u8>) {
    module.push(id);
    leb(payload.len(), module);
    module.extend_from_slice(payload);
}

fn custom(name: &str, data: &[u8]) -> Vec<u8> {
    let mut payload = Vec::new();
    leb(name.len(), &mut payload);
    payload.extend_from_slice(name.as_bytes());
    payload.extend_from_slice(data);
    let mut encoded = Vec::new();
    section(0, &payload, &mut encoded);
    encoded
}

fn raw_artifact(manifest: &[u8], module: &[u8]) -> Vec<u8> {
    [module, &custom("hiewbie.manifest", manifest)].concat()
}

/// A small, valid guest with the ABI signatures used by the loader. Its ABI
/// probe can trap to prove default inspection/validation never executes it.
fn guest(trapping_abi: bool, start: bool) -> Vec<u8> {
    let abi: &[u8] = if trapping_abi {
        &[0, 0x00, 0x0b]
    } else {
        &[0, 0x41, 1, 0x0b]
    };
    guest_with_abi(abi, start, false)
}

/// Bodies include the local declaration count and final end instruction.
/// Every non-ABI entry point traps, so a successful probe also proves that
/// the host did not invoke the plugin's input, analysis or output exports.
fn guest_with_abi(abi: &[u8], start: bool, imports_cursor: bool) -> Vec<u8> {
    let mut module = HEADER.to_vec();
    section(
        1,
        &[
            4, 0x60, 0, 1, 0x7f, 0x60, 1, 0x7f, 1, 0x7f, 0x60, 0, 0, 0x60, 0, 1, 0x7e,
        ],
        &mut module,
    );
    if imports_cursor {
        let mut import = vec![1];
        for name in ["hiewbie", "cursor"] {
            leb(name.len(), &mut import);
            import.extend_from_slice(name.as_bytes());
        }
        import.extend([0, 3]); // function import, () -> i64
        section(2, &import, &mut module);
    }
    let mut functions = vec![4 + u8::from(start), 0, 1, 1, 0];
    if start {
        functions.push(2);
    }
    section(3, &functions, &mut module);
    section(5, &[1, 1, 1, 2], &mut module);
    let mut exports = vec![5];
    for (name, kind, index) in [
        ("memory", 2, 0),
        ("hiewbie_abi", 0, 0),
        ("hiewbie_input", 0, 1),
        ("hiewbie_analyze", 0, 2),
        ("hiewbie_output", 0, 3),
    ] {
        leb(name.len(), &mut exports);
        exports.extend_from_slice(name.as_bytes());
        exports.extend([
            kind,
            index
                + if kind == 0 {
                    u8::from(imports_cursor)
                } else {
                    0
                },
        ]);
    }
    section(7, &exports, &mut module);
    if start {
        section(8, &[4 + u8::from(imports_cursor)], &mut module);
    }
    let mut bodies: Vec<&[u8]> = vec![abi, &[0, 0x00, 0x0b], &[0, 0x00, 0x0b], &[0, 0x00, 0x0b]];
    if start {
        bodies.push(&[0, 0x00, 0x0b]);
    }
    let mut code = vec![bodies.len() as u8];
    for body in bodies {
        leb(body.len(), &mut code);
        code.extend_from_slice(body);
    }
    section(10, &code, &mut module);
    module
}

#[test]
fn canonical_roundtrip_all_kinds_preserves_crlf_and_unrelated_sections() {
    for (kind, source) in [
        ("plugin", PLUGIN),
        ("operation", OPERATION),
        ("key-map", KEY_MAP),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let source = source.replace('\n', "\r\n");
        let mut module = if kind == "plugin" {
            guest(false, false)
        } else {
            HEADER.to_vec()
        };
        module.extend(custom("author-note", b"\0custom payload\xff"));
        let source_path = file(directory.path(), "metadata with spaces.manifest", &source);
        let module_path = file(directory.path(), "guest with spaces.wasm", &module);
        let output = directory.path().join("výstup плагин.hxe");
        run(
            hxe()
                .arg("pack")
                .arg("--manifest")
                .arg(&source_path)
                .arg("--module")
                .arg(&module_path)
                .arg("--output")
                .arg(&output),
            0,
        );
        let expected = pack(&source, Some(&module)).unwrap();
        assert_eq!(fs::read(&output).unwrap(), expected);

        let extracted = directory.path().join("extracted");
        run(
            hxe()
                .arg("unpack")
                .arg(&output)
                .arg("--output-dir")
                .arg(&extracted),
            0,
        );
        assert_eq!(
            fs::read(extracted.join("extension.manifest")).unwrap(),
            source.as_bytes()
        );
        assert_eq!(fs::read(extracted.join("module.wasm")).unwrap(), module);
        assert_eq!(fs::read_dir(&extracted).unwrap().count(), 2);
        let repacked = directory.path().join("repacked.hxe");
        run(
            hxe()
                .arg("pack")
                .arg("--manifest")
                .arg(extracted.join("extension.manifest"))
                .arg("--module")
                .arg(extracted.join("module.wasm"))
                .arg("--output")
                .arg(&repacked),
            0,
        );
        assert_eq!(fs::read(repacked).unwrap(), expected);
        run(hxe().arg("validate").arg(output), 0);
    }
}

#[test]
fn data_only_pack_can_omit_module_but_plugin_cannot() {
    let directory = tempfile::tempdir().unwrap();
    let source = file(directory.path(), "source.manifest", OPERATION);
    let output = directory.path().join("data.hxe");
    for manifest in [OPERATION, KEY_MAP] {
        fs::write(&source, manifest).unwrap();
        run(
            hxe()
                .arg("pack")
                .arg("--manifest")
                .arg(&source)
                .arg("--output")
                .arg(&output)
                .arg("--force"),
            0,
        );
        let bytes = fs::read(&output).unwrap();
        assert_eq!(Artifact::parse(&bytes).unwrap().module_bytes(), HEADER);
    }
    fs::write(&source, PLUGIN).unwrap();
    let existing = fs::read(&output).unwrap();
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(&source)
            .arg("--output")
            .arg(&output)
            .arg("--force"),
        1,
    );
    assert_eq!(fs::read(output).unwrap(), existing);
}

#[test]
fn nonfinal_metadata_extracts_original_bytes_and_repacking_is_canonical() {
    let directory = tempfile::tempdir().unwrap();
    let before = custom("before", b"one");
    let after = custom("after", b"two");
    let metadata = custom("hiewbie.manifest", OPERATION.as_bytes());
    let original = [HEADER, &before, &metadata, &after].concat();
    let input = file(directory.path(), "external.hxe", &original);
    let extracted = directory.path().join("extracted");
    run(
        hxe()
            .arg("unpack")
            .arg(&input)
            .arg("--output-dir")
            .arg(&extracted),
        0,
    );
    let module = [HEADER, &before, &after].concat();
    assert_eq!(fs::read(extracted.join("module.wasm")).unwrap(), module);
    assert_eq!(
        fs::read(extracted.join("extension.manifest")).unwrap(),
        OPERATION.as_bytes()
    );
    let output = directory.path().join("repacked.hxe");
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(extracted.join("extension.manifest"))
            .arg("--module")
            .arg(extracted.join("module.wasm"))
            .arg("--output")
            .arg(&output),
        0,
    );
    let repacked = fs::read(output).unwrap();
    assert_eq!(repacked, pack(OPERATION, Some(&module)).unwrap());
    assert_ne!(repacked, original);
}

#[test]
fn info_json_and_raw_manifest_preserve_declarations_without_abi_execution() {
    let directory = tempfile::tempdir().unwrap();
    let source = PLUGIN.replace('\n', "\r\n");
    let module = guest(true, false);
    let bytes = pack(&source, Some(&module)).unwrap();
    let path = file(directory.path(), "trapping-abi.hxe", &bytes);
    let validation = json(hxe().arg("validate").arg(&path).arg("--json"), 0);
    assert_eq!(
        validation["files"][0]["abi_probe"]["status"],
        "not_requested"
    );
    assert!(validation["files"][0]["abi_probe"]["guest_abi"].is_null());
    let manifest = file(directory.path(), "source.manifest", &source);
    let wasm = file(directory.path(), "source.wasm", &module);
    let packed = directory.path().join("packed.hxe");
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(manifest)
            .arg("--module")
            .arg(wasm)
            .arg("--output")
            .arg(&packed),
        0,
    );
    assert_eq!(fs::read(packed).unwrap(), bytes);
    let info = json(hxe().arg("info").arg(&path).arg("--json"), 0);
    assert_eq!(info["kind"], "plugin");
    assert_eq!(info["id"], "fixture");
    assert_eq!(info["name"], "Fixture");
    assert_eq!(info["version"], "1.2.3");
    assert_eq!(info["wasm_version"], 1);
    assert_eq!(info["manifest_schema"], 4);
    assert!(info["guest_abi"].is_null());
    assert_eq!(info["artifact_bytes"], bytes.len());
    assert_eq!(info["module_bytes"], module.len());
    assert_eq!(info["manifest_bytes"], source.len());
    assert_eq!(info["manifest"], source);
    assert_eq!(
        info["declarations"]["help"],
        serde_json::json!(["First line", "Second line"])
    );
    let raw = run(hxe().arg("info").arg(&path).arg("--manifest"), 0);
    assert_eq!(raw.stdout, source.as_bytes());
    assert!(raw.stderr.is_empty());
    let alias = json(hxe().arg("inspect").arg(&path).arg("--json"), 0);
    assert_eq!(alias, info);
    let checksum = json(hxe().arg("checksum").arg(path).arg("--json"), 0);
    assert_eq!(info["artifact_sha256"], checksum["sha256"]);
}

#[test]
fn explicit_abi_probe_reports_versions_failures_and_later_batch_results() {
    let directory = tempfile::tempdir().unwrap();
    let integrated = PLUGIN.replace(
        "input=window\n",
        "input=window\ncommand=run:-:Run:Run fixture\nplacement=run:index\napplies=run:document,idle\n",
    );
    let multiple = integrated
        .replace(
            "command=run:-:Run:Run fixture\n",
            "command=run:-:Run:Run fixture\ncommand=again:-:Again:Run again\n",
        )
        .replace(
            "placement=run:index\n",
            "placement=run:index\nplacement=again:index\n",
        )
        .replace(
            "applies=run:document,idle\n",
            "applies=run:document,idle\napplies=again:document,idle\n",
        );
    let abi_two = guest_with_abi(&[0, 0x41, 2, 0x0b], false, false);
    let mut invalid_initial_data = guest(false, false);
    // A one-byte active data segment just beyond the initial memory. This
    // validates structurally but cannot be instantiated.
    section(
        11,
        &[1, 0, 0x41, 0x80, 0x80, 4, 0x0b, 1, 42],
        &mut invalid_initial_data,
    );
    let cases = [
        (
            "abi-one",
            guest(false, false),
            PLUGIN.to_owned(),
            "supported",
            Some(1),
        ),
        (
            "unsupported",
            guest_with_abi(&[0, 0x41, 3, 0x0b], false, false),
            PLUGIN.to_owned(),
            "unsupported",
            Some(3),
        ),
        (
            "negative",
            guest_with_abi(&[0, 0x41, 0x7f, 0x0b], false, false),
            PLUGIN.to_owned(),
            "unsupported",
            Some(-1),
        ),
        (
            "abi-two-no-commands",
            abi_two.clone(),
            PLUGIN.to_owned(),
            "incompatible",
            Some(2),
        ),
        (
            "abi-one-multiple-commands",
            guest(false, false),
            multiple,
            "incompatible",
            Some(1),
        ),
        ("trap", guest(true, false), PLUGIN.to_owned(), "trap", None),
        // loop { br 0 }; the trailing return is structurally valid but unreachable.
        (
            "loop",
            guest_with_abi(&[0, 0x03, 0x40, 0x0c, 0, 0x0b, 0x41, 1, 0x0b], false, false),
            PLUGIN.to_owned(),
            "fuel_exhausted",
            None,
        ),
        // memory.grow 2 exceeds this fixture's declared two-page maximum.
        (
            "memory",
            guest_with_abi(&[0, 0x41, 2, 0x40, 0, 0x1a, 0x41, 1, 0x0b], false, false),
            PLUGIN.to_owned(),
            "resource_limit",
            None,
        ),
        // Even a normally direct read-only host getter must trap during a probe.
        (
            "host-cursor",
            guest_with_abi(&[0, 0x10, 0, 0x1a, 0x41, 1, 0x0b], false, true),
            PLUGIN.replace("input=window", "input=document"),
            "host_call",
            None,
        ),
        (
            "initial-data",
            invalid_initial_data,
            PLUGIN.to_owned(),
            "instantiation_failed",
            None,
        ),
        ("abi-two", abi_two, integrated, "supported", Some(2)),
    ];
    let files: Vec<_> = cases
        .iter()
        .map(|(name, module, manifest, _, _)| {
            file(
                directory.path(),
                &format!("{name}.hxe"),
                pack(manifest, Some(module)).unwrap(),
            )
        })
        .collect();
    let static_report = json(hxe().arg("validate").args(&files).arg("--json"), 0);
    let report = json(
        hxe()
            .arg("validate")
            .args(&files)
            .args(["--probe-abi", "--json"]),
        1,
    );
    assert_eq!(report["valid"], false);
    let rows = report["files"].as_array().unwrap();
    assert_eq!(rows.len(), cases.len());
    for (index, ((name, _, _, status, abi), row)) in cases.iter().zip(rows).enumerate() {
        assert_eq!(row["abi_probe"]["status"], *status, "{name}: {row}");
        assert_eq!(
            row["abi_probe"]["guest_abi"],
            serde_json::json!(abi),
            "{name}: {row}"
        );
        assert_eq!(row["valid"], *status == "supported", "{name}: {row}");
        assert_eq!(
            row["error"].is_null(),
            *status == "supported",
            "{name}: {row}"
        );
        assert_eq!(
            row["artifact_sha256"],
            static_report["files"][index]["artifact_sha256"]
        );
        assert!(row["artifact_sha256"].is_string());
    }
    let text = run(
        hxe()
            .arg("validate")
            .arg(files.last().unwrap())
            .arg("--probe-abi"),
        0,
    );
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("ABI 2 supported")
    );
    assert!(text.stderr.is_empty());
}

#[test]
fn abi_probe_skips_data_only_and_reports_failures_before_execution() {
    let directory = tempfile::tempdir().unwrap();
    let malformed = file(directory.path(), "malformed.hxe", HEADER);
    let no_exports = file(
        directory.path(),
        "no-exports.hxe",
        pack(PLUGIN, Some(HEADER)).unwrap(),
    );
    let start = file(
        directory.path(),
        "start.hxe",
        pack(PLUGIN, Some(&guest(false, true))).unwrap(),
    );
    let operation = file(
        directory.path(),
        "operation.hxe",
        pack(OPERATION, None).unwrap(),
    );
    let keys = file(directory.path(), "keys.hxe", pack(KEY_MAP, None).unwrap());
    let missing = directory.path().join("missing.hxe");
    let inputs = [&malformed, &no_exports, &start, &missing, &operation, &keys];
    let report = json(
        hxe()
            .arg("validate")
            .args(inputs)
            .args(["--probe-abi", "--json"]),
        1,
    );
    let rows = report["files"].as_array().unwrap();
    assert_eq!(rows.len(), inputs.len());
    for row in &rows[..4] {
        assert_eq!(row["valid"], false);
        assert_eq!(row["abi_probe"]["status"], "not_run");
        assert!(row["abi_probe"]["guest_abi"].is_null());
        assert!(row["artifact_sha256"].is_null());
    }
    for row in &rows[4..] {
        assert_eq!(row["valid"], true);
        assert_eq!(row["abi_probe"]["status"], "not_applicable");
        assert!(row["abi_probe"]["guest_abi"].is_null());
        assert!(row["artifact_sha256"].is_string());
    }
    let text = run(hxe().arg("validate").arg(&operation).arg("--probe-abi"), 0);
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("ABI not applicable")
    );
    let default = json(hxe().arg("validate").arg(&malformed).arg("--json"), 1);
    assert_eq!(default["files"][0]["abi_probe"]["status"], "not_requested");
}

#[test]
fn validation_applies_static_loader_rules_but_info_and_unpack_allow_inspection() {
    let directory = tempfile::tempdir().unwrap();
    for (name, module) in [
        ("missing-exports", HEADER.to_vec()),
        ("start", guest(false, true)),
    ] {
        let path = file(
            directory.path(),
            &format!("{name}.hxe"),
            pack(PLUGIN, Some(&module)).unwrap(),
        );
        let report = json(hxe().arg("validate").arg(&path).arg("--json"), 1);
        assert_eq!(report["valid"], false);
        assert_eq!(report["files"][0]["valid"], false);
        assert!(
            report["files"][0]["error"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        json(hxe().arg("info").arg(&path).arg("--json"), 0);
        run(
            hxe()
                .arg("unpack")
                .arg(&path)
                .arg("--output-dir")
                .arg(directory.path().join(name)),
            0,
        );
        let source = file(directory.path(), "plugin.manifest", PLUGIN);
        let wasm = file(directory.path(), "plugin.wasm", &module);
        let target = directory.path().join("must-not-be-published.hxe");
        run(
            hxe()
                .arg("pack")
                .arg("--manifest")
                .arg(source)
                .arg("--module")
                .arg(wasm)
                .arg("--output")
                .arg(&target),
            1,
        );
        assert!(!target.exists());
    }
}

#[test]
fn every_checked_in_plugin_and_key_map_passes_static_and_abi_validation() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut files = Vec::new();
    for directory in fs::read_dir(examples.join("plugins")).unwrap() {
        let directory = directory.unwrap().path();
        if directory.is_dir() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|suffix| suffix == "hxe") {
                    files.push(path);
                }
            }
        }
    }
    assert!(!files.is_empty());
    let plugins = files.len();
    for entry in fs::read_dir(examples.join("key-maps")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|suffix| suffix == "hxe") {
            files.push(path);
        }
    }
    assert!(files.len() > plugins);
    files.sort();
    let report = json(hxe().arg("validate").args(&files).arg("--json"), 0);
    assert_eq!(report["valid"], true);
    assert_eq!(report["files"].as_array().unwrap().len(), files.len());
    for entry in report["files"].as_array().unwrap() {
        assert_eq!(entry["valid"], true);
        assert!(entry["error"].is_null());
        assert_eq!(entry["abi_probe"]["status"], "not_requested");
    }
    let probed = json(
        hxe()
            .arg("validate")
            .args(&files)
            .args(["--probe-abi", "--json"]),
        0,
    );
    let entries = probed["files"].as_array().unwrap();
    assert_eq!(entries.len(), files.len());
    for (path, entry) in files.iter().zip(entries) {
        assert_eq!(entry["valid"], true);
        assert!(entry["error"].is_null());
        let bytes = fs::read(path).unwrap();
        match Artifact::parse(&bytes).unwrap().descriptor {
            hiewbie_core::extensions::Descriptor::Analysis(_) => {
                assert_eq!(entry["abi_probe"]["status"], "supported");
                assert!(matches!(
                    entry["abi_probe"]["guest_abi"].as_i64(),
                    Some(1 | 2)
                ));
            }
            _ => {
                assert_eq!(entry["abi_probe"]["status"], "not_applicable");
                assert!(entry["abi_probe"]["guest_abi"].is_null());
            }
        }
    }
}

#[test]
fn malformed_artifacts_fail_and_batch_validation_keeps_later_results() {
    let directory = tempfile::tempdir().unwrap();
    let valid = pack(OPERATION, None).unwrap();
    let mut duplicate = valid.clone();
    duplicate.extend(custom("hiewbie.manifest", OPERATION.as_bytes()));
    let mut standard_section = HEADER.to_vec();
    section(1, &[0], &mut standard_section);
    let mut unsupported_simd = HEADER.to_vec();
    section(1, &[1, 0x60, 1, 0x7b, 0], &mut unsupported_simd);
    let failures = [
        HEADER.to_vec(),
        duplicate,
        raw_artifact(&[0xff], HEADER),
        raw_artifact(b"", HEADER),
        raw_artifact(
            OPERATION.replace("extension 4", "extension 9").as_bytes(),
            HEADER,
        ),
        raw_artifact(OPERATION.as_bytes(), &standard_section),
        raw_artifact(PLUGIN.as_bytes(), &unsupported_simd),
        [valid.as_slice(), &[1, 0xff]].concat(),
        OPERATION.as_bytes().to_vec(),
    ];
    for (index, bytes) in failures.into_iter().enumerate() {
        let bad = file(directory.path(), &format!("bad-{index}.hxe"), bytes);
        run(hxe().arg("validate").arg(&bad), 1);
        run(hxe().arg("info").arg(bad), 1);
    }
    let good = file(directory.path(), "good.hxe", valid);
    let missing = directory.path().join("missing.hxe");
    let broken = directory.path().join("bad-0.hxe");
    let report = json(
        hxe()
            .arg("validate")
            .arg(&broken)
            .arg(&good)
            .arg(&missing)
            .arg("--json"),
        1,
    );
    let files = report["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    assert_eq!(files[0]["valid"], false);
    assert_eq!(files[1]["valid"], true);
    assert_eq!(files[2]["valid"], false);
    assert_eq!(files[1]["path"], good.to_string_lossy().as_ref());
}

#[test]
fn checksum_is_independent_of_parsing_and_matches_known_sha256() {
    let directory = tempfile::tempdir().unwrap();
    let path = file(directory.path(), "damaged.hxe", b"abc");
    let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let output = run(
        hxe()
            .current_dir(directory.path())
            .args(["checksum", "damaged.hxe"]),
        0,
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{digest}  damaged.hxe\n")
    );
    let report = json(
        hxe()
            .arg("checksum")
            .arg(&path)
            .arg("--expect")
            .arg(digest.to_uppercase())
            .arg("--json"),
        0,
    );
    assert_eq!(report["algorithm"], "sha256");
    assert_eq!(report["sha256"], digest);
    assert_eq!(report["expected"], digest);
    assert_eq!(report["matches"], true);
    let mismatch = json(
        hxe()
            .arg("checksum")
            .arg(&path)
            .arg("--expect")
            .arg("00".repeat(32))
            .arg("--json"),
        1,
    );
    assert_eq!(mismatch["matches"], false);
    assert_eq!(mismatch["sha256"], digest);
    run(hxe().arg("validate").arg(path), 1);
}

#[test]
fn metadata_changes_artifact_identity_but_renaming_does_not() {
    let directory = tempfile::tempdir().unwrap();
    let first = file(
        directory.path(),
        "first.hxe",
        pack(OPERATION, None).unwrap(),
    );
    let second = file(
        directory.path(),
        "second.hxe",
        pack(&OPERATION.replace("name=Fixture", "name=Changed"), None).unwrap(),
    );
    let one = json(hxe().arg("checksum").arg(&first).arg("--json"), 0);
    let two = json(hxe().arg("checksum").arg(second).arg("--json"), 0);
    assert_ne!(one["sha256"], two["sha256"]);
    let moved = directory.path().join("different name.hxe");
    fs::rename(first, &moved).unwrap();
    let renamed = json(hxe().arg("checksum").arg(moved).arg("--json"), 0);
    assert_eq!(one["sha256"], renamed["sha256"]);
    assert!(renamed["expected"].is_null());
    assert!(renamed["matches"].is_null());
}

#[test]
fn pack_refuses_overwrite_checks_without_writing_and_rejects_packaged_modules() {
    let directory = tempfile::tempdir().unwrap();
    let source = file(directory.path(), "source.manifest", OPERATION);
    let output = file(directory.path(), "existing.hxe", b"sentinel");
    let mut command = hxe();
    command
        .arg("pack")
        .arg("--manifest")
        .arg(&source)
        .arg("--output")
        .arg(&output);
    run(&mut command, 1);
    assert_eq!(fs::read(&output).unwrap(), b"sentinel");
    run(command.arg("--force"), 0);
    let expected = fs::read(&output).unwrap();
    let before = fs::metadata(&output).unwrap().modified().unwrap();
    let mut check = hxe();
    check
        .arg("pack")
        .arg("--manifest")
        .arg(&source)
        .arg("--output")
        .arg(&output)
        .arg("--check");
    run(&mut check, 0);
    assert_eq!(fs::metadata(&output).unwrap().modified().unwrap(), before);
    fs::write(&source, KEY_MAP).unwrap();
    run(&mut check, 1);
    assert_eq!(fs::read(&output).unwrap(), expected);
    fs::remove_file(&output).unwrap();
    run(&mut check, 1);
    assert!(!output.exists());
    let annotated = file(directory.path(), "already.wasm", &expected);
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(&source)
            .arg("--module")
            .arg(annotated)
            .arg("--output")
            .arg(&output),
        1,
    );
    assert!(!output.exists());
}

#[test]
fn unpack_preflights_both_outputs_and_force_preserves_unrelated_files() {
    let directory = tempfile::tempdir().unwrap();
    let input = file(
        directory.path(),
        "source.hxe",
        pack(OPERATION, None).unwrap(),
    );
    let output = directory.path().join("output");
    fs::create_dir(&output).unwrap();
    file(&output, "module.wasm", b"keep module");
    file(&output, "unrelated", b"keep unrelated");
    run(
        hxe()
            .arg("unpack")
            .arg(&input)
            .arg("--output-dir")
            .arg(&output),
        1,
    );
    assert!(!output.join("extension.manifest").exists());
    assert_eq!(
        fs::read(output.join("module.wasm")).unwrap(),
        b"keep module"
    );
    run(
        hxe()
            .arg("unpack")
            .arg(&input)
            .arg("--output-dir")
            .arg(&output)
            .arg("--force"),
        0,
    );
    assert_eq!(
        fs::read(output.join("extension.manifest")).unwrap(),
        OPERATION.as_bytes()
    );
    assert_eq!(fs::read(output.join("module.wasm")).unwrap(), HEADER);
    assert_eq!(
        fs::read(output.join("unrelated")).unwrap(),
        b"keep unrelated"
    );
    fs::remove_file(output.join("module.wasm")).unwrap();
    fs::create_dir(output.join("module.wasm")).unwrap();
    file(&output, "extension.manifest", b"unchanged metadata");
    run(
        hxe()
            .arg("unpack")
            .arg(&input)
            .arg("--output-dir")
            .arg(&output)
            .arg("--force"),
        1,
    );
    assert_eq!(
        fs::read(output.join("extension.manifest")).unwrap(),
        b"unchanged metadata"
    );
}

#[test]
fn pack_and_unpack_reject_source_paths_and_hardlink_aliases() {
    let directory = tempfile::tempdir().unwrap();
    // A source manifest may have any suffix, making a same-path .hxe output a
    // useful regression independent of extension-suffix policy.
    let source = file(directory.path(), "source.hxe", OPERATION);
    let alias = directory.path().join("alias.hxe");
    fs::hard_link(&source, &alias).unwrap();
    for target in [&source, &alias] {
        run(
            hxe()
                .arg("pack")
                .arg("--manifest")
                .arg(&source)
                .arg("--output")
                .arg(target)
                .arg("--force"),
            1,
        );
        assert_eq!(fs::read(&source).unwrap(), OPERATION.as_bytes());
        assert_eq!(fs::read(&alias).unwrap(), OPERATION.as_bytes());
    }
    let module = file(directory.path(), "module.hxe", HEADER);
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(&source)
            .arg("--module")
            .arg(&module)
            .arg("--output")
            .arg(&module)
            .arg("--force"),
        1,
    );
    assert_eq!(fs::read(module).unwrap(), HEADER);
    let artifact = pack(OPERATION, None).unwrap();
    let input = file(directory.path(), "input.hxe", &artifact);
    let output = directory.path().join("output");
    fs::create_dir(&output).unwrap();
    fs::hard_link(&input, output.join("module.wasm")).unwrap();
    run(
        hxe()
            .arg("unpack")
            .arg(&input)
            .arg("--output-dir")
            .arg(&output)
            .arg("--force"),
        1,
    );
    assert!(!output.join("extension.manifest").exists());
    assert_eq!(fs::read(input).unwrap(), artifact);
}

#[test]
fn bounded_reads_accept_limits_and_reject_oversized_or_nonregular_inputs() {
    let directory = tempfile::tempdir().unwrap();
    // Schema 4 rejects blank padding lines. Use valid printable Unicode help
    // to reach the byte budget without exceeding either help-line limit.
    let mut source = PLUGIN[..PLUGIN.find("help=").unwrap()].to_owned();
    while MAX_MANIFEST_BYTES - source.len() > 254 {
        source.push_str(&format!("help={}\n", "\u{1d11e}".repeat(62)));
    }
    let remaining = MAX_MANIFEST_BYTES - source.len() - 6;
    source.push_str(&format!(
        "help={}{}\n",
        "\u{1d11e}".repeat(remaining / 4),
        "x".repeat(remaining % 4)
    ));
    assert_eq!(source.len(), MAX_MANIFEST_BYTES);
    let metadata = file(directory.path(), "source.manifest", &source);
    let mut module = guest(false, false);
    module.extend(custom(
        "padding",
        &vec![0; MAX_MODULE_BYTES - module.len() - 12],
    ));
    assert_eq!(module.len(), MAX_MODULE_BYTES);
    let wasm = file(directory.path(), "module.wasm", module);
    let target = directory.path().join("limits.hxe");
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(&metadata)
            .arg("--module")
            .arg(&wasm)
            .arg("--output")
            .arg(&target),
        0,
    );
    run(hxe().arg("validate").arg(&target), 0);
    let original = fs::read(&target).unwrap();
    File::options()
        .write(true)
        .open(&metadata)
        .unwrap()
        .set_len((MAX_MANIFEST_BYTES + 1) as u64)
        .unwrap();
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(&metadata)
            .arg("--output")
            .arg(&target)
            .arg("--force"),
        1,
    );
    fs::write(&metadata, OPERATION).unwrap();
    File::options()
        .write(true)
        .open(&wasm)
        .unwrap()
        .set_len((MAX_MODULE_BYTES + 1) as u64)
        .unwrap();
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(&metadata)
            .arg("--module")
            .arg(&wasm)
            .arg("--output")
            .arg(&target)
            .arg("--force"),
        1,
    );
    assert_eq!(fs::read(&target).unwrap(), original);
    File::options()
        .write(true)
        .open(&target)
        .unwrap()
        .set_len((MAX_ARTIFACT_BYTES + 1) as u64)
        .unwrap();
    run(hxe().arg("validate").arg(&target), 1);
    run(hxe().arg("checksum").arg(&target), 0);
    let folder = directory.path().join("directory.hxe");
    fs::create_dir(&folder).unwrap();
    for command in ["info", "validate", "checksum"] {
        run(hxe().arg(command).arg(&folder), 1);
    }
}

#[test]
fn help_version_usage_errors_and_option_like_unicode_paths() {
    let help = run(hxe().arg("--help"), 0);
    let help = String::from_utf8(help.stdout).unwrap();
    for command in ["pack", "unpack", "validate", "info", "checksum"] {
        assert!(help.contains(command));
        run(hxe().arg(command).arg("--help"), 0);
    }
    let help = run(hxe().args(["validate", "--help"]), 0);
    assert!(
        String::from_utf8(help.stdout)
            .unwrap()
            .contains("--probe-abi")
    );
    let version = run(hxe().arg("--version"), 0);
    assert!(
        String::from_utf8(version.stdout)
            .unwrap()
            .contains(env!("CARGO_PKG_VERSION"))
    );
    for args in [
        vec![],
        vec!["unknown"],
        vec!["validate"],
        vec!["validate", "--probe-abi"],
        vec!["validate", "file.hxe", "--probe-abi", "--probe-abi"],
        vec!["info", "file.hxe", "--probe-abi"],
        vec!["inspect", "file.hxe", "--probe-abi"],
        vec!["pack", "--probe-abi"],
        vec!["unpack", "file.hxe", "--probe-abi"],
        vec!["checksum", "file.hxe", "--probe-abi"],
        vec!["info"],
        vec!["pack", "--manifest"],
        vec!["info", "file.hxe", "--json", "--manifest"],
        vec!["validate", "file.hxe", "--json", "--json"],
        vec![
            "pack",
            "--manifest",
            "a",
            "--manifest",
            "b",
            "--output",
            "x.hxe",
        ],
        vec![
            "pack",
            "--manifest",
            "a",
            "--output",
            "x.hxe",
            "--force",
            "--check",
        ],
        vec!["checksum", "file.hxe", "--expect", "123"],
        vec!["info", "file.hxe", "--unknown"],
    ] {
        let output = run(hxe().args(args), 2);
        assert!(!output.stderr.is_empty());
    }
    let directory = tempfile::tempdir().unwrap();
    let name = "--плагин český.hxe";
    file(directory.path(), name, pack(KEY_MAP, None).unwrap());
    let report = json(
        hxe()
            .current_dir(directory.path())
            .args(["info", "--json", "--", name]),
        0,
    );
    assert_eq!(report["kind"], "key-map");
    run(
        hxe()
            .current_dir(directory.path())
            .args(["validate", "--probe-abi", "--", name]),
        0,
    );
    run(
        hxe()
            .current_dir(directory.path())
            .args(["checksum", "--", name]),
        0,
    );
}

#[cfg(unix)]
#[test]
fn symlink_destinations_are_rejected_even_with_force() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().unwrap();
    let source = file(directory.path(), "source.manifest", OPERATION);
    let sentinel = file(directory.path(), "sentinel", b"unchanged");
    let output = directory.path().join("output.hxe");
    symlink(&sentinel, &output).unwrap();
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(source)
            .arg("--output")
            .arg(&output)
            .arg("--force"),
        1,
    );
    assert_eq!(fs::read(&sentinel).unwrap(), b"unchanged");
    assert!(
        fs::symlink_metadata(&output)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let input = file(
        directory.path(),
        "input.hxe",
        pack(OPERATION, None).unwrap(),
    );
    let extracted = directory.path().join("extracted");
    fs::create_dir(&extracted).unwrap();
    symlink(&sentinel, extracted.join("module.wasm")).unwrap();
    run(
        hxe()
            .arg("unpack")
            .arg(&input)
            .arg("--output-dir")
            .arg(&extracted)
            .arg("--force"),
        1,
    );
    assert!(!extracted.join("extension.manifest").exists());
    assert_eq!(fs::read(&sentinel).unwrap(), b"unchanged");
    fs::remove_file(extracted.join("module.wasm")).unwrap();
    symlink(
        directory.path().join("missing"),
        extracted.join("module.wasm"),
    )
    .unwrap();
    run(
        hxe()
            .arg("unpack")
            .arg(&input)
            .arg("--output-dir")
            .arg(&extracted)
            .arg("--force"),
        1,
    );
    assert!(!extracted.join("extension.manifest").exists());

    let actual_directory = directory.path().join("actual-directory");
    fs::create_dir(&actual_directory).unwrap();
    file(&actual_directory, "unrelated", b"keep unrelated");
    let linked_directory = directory.path().join("linked-directory");
    symlink(&actual_directory, &linked_directory).unwrap();
    for destination in [linked_directory.clone(), linked_directory.join("")] {
        run(
            hxe()
                .arg("unpack")
                .arg(&input)
                .arg("--output-dir")
                .arg(destination)
                .arg("--force"),
            1,
        );
        assert_eq!(fs::read_dir(&actual_directory).unwrap().count(), 1);
        assert_eq!(
            fs::read(actual_directory.join("unrelated")).unwrap(),
            b"keep unrelated"
        );
    }
}

#[cfg(unix)]
#[test]
fn force_preserves_permissions_of_existing_pack_and_unpack_outputs() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let source = file(directory.path(), "source.manifest", OPERATION);
    let artifact = file(directory.path(), "output.hxe", b"old output");
    fs::set_permissions(&artifact, fs::Permissions::from_mode(0o644)).unwrap();
    run(
        hxe()
            .arg("pack")
            .arg("--manifest")
            .arg(source)
            .arg("--output")
            .arg(&artifact)
            .arg("--force"),
        0,
    );
    assert_eq!(
        fs::metadata(&artifact).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert_eq!(fs::read(&artifact).unwrap(), pack(OPERATION, None).unwrap());

    let output = directory.path().join("unpacked");
    fs::create_dir(&output).unwrap();
    let manifest = file(&output, "extension.manifest", b"old metadata");
    let module = file(&output, "module.wasm", b"old module");
    for path in [&manifest, &module] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
    }
    run(
        hxe()
            .arg("unpack")
            .arg(artifact)
            .arg("--output-dir")
            .arg(output)
            .arg("--force"),
        0,
    );
    for path in [&manifest, &module] {
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o644
        );
    }
    assert_eq!(fs::read(manifest).unwrap(), OPERATION.as_bytes());
    assert_eq!(fs::read(module).unwrap(), HEADER);
}

#[cfg(unix)]
#[test]
fn fifo_inputs_are_rejected_without_blocking() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let directory = tempfile::tempdir().unwrap();
    let fifo = directory.path().join("pipe.hxe");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    for command in ["validate", "info", "checksum"] {
        let mut child = hxe()
            .arg(command)
            .arg(&fifo)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(1), "{command} accepted a FIFO");
                break;
            }
            if Instant::now() > deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("{command} blocked on a FIFO");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
