use std::collections::BTreeMap;
use std::path::PathBuf;

use flate2::{Crc, GzBuilder};
use serde_json::{Value, json};

use super::*;
use crate::package::{archive_bytes, mode};

type Files = BTreeMap<String, Vec<u8>>;

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const OTHER_COMMIT: &str = "fedcba9876543210fedcba9876543210fedcba98";

fn manifest() -> Manifest {
    serde_json::from_str(include_str!("../../../build/targets.json")).unwrap()
}

fn asset_name(template: &str) -> String {
    template.replace("{version}", VERSION)
}

/// Versions that a hosted runner of the selected minimum reports. A macOS
/// runner has a later update of the selected release, such as 15.8.3 for 15.0.
fn hosted_versions(target: &Target) -> BTreeMap<String, String> {
    let mut versions = target.runtime.minimum_versions.clone();
    if target.runtime.system == System::Macos {
        versions.insert("os".into(), hosted_macos(target));
    }
    versions
}

/// A hosted runner of the selected release runs a newer kernel.
fn runner_versions(target: &Target) -> BTreeMap<String, String> {
    let mut versions = target.runtime.minimum_versions.clone();
    if let Some(kernel) = versions.get_mut("kernel") {
        *kernel = "6.8.0".into();
    }
    versions
}

fn hosted_macos(target: &Target) -> String {
    let floor = &target.runtime.minimum_versions["os"];
    format!("{}.8.3", floor.split('.').next().unwrap())
}

fn write_json(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

fn recorded(files: &Files, with_mode: bool) -> Value {
    files
        .iter()
        .map(|(name, bytes)| {
            let mut record = json!({"size": bytes.len(), "sha256": sha256(bytes)});
            if with_mode {
                record["mode"] = json!(mode(name));
            }
            (name.clone(), record)
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn tar_gz(stem: &str, files: &Files) -> Vec<u8> {
    archive_bytes(false, stem, files)
}

/// A browser-style ZIP: stored entries at the root and one directory entry.
fn stored_zip(files: &Files) -> Vec<u8> {
    let mut output = Vec::new();
    let mut central = Vec::new();
    let mut entries = vec![("notices/".to_owned(), Vec::new())];
    entries.extend(
        files
            .iter()
            .map(|(name, bytes)| (name.clone(), bytes.clone())),
    );
    for (name, bytes) in &entries {
        let mut crc = Crc::new();
        crc.update(bytes);
        let mut fields = Vec::new();
        fields.extend(0_u16.to_le_bytes()); // flags
        fields.extend(0_u16.to_le_bytes()); // stored
        fields.extend(0_u32.to_le_bytes()); // time and date
        fields.extend(crc.sum().to_le_bytes());
        fields.extend(u32::try_from(bytes.len()).unwrap().to_le_bytes());
        fields.extend(u32::try_from(bytes.len()).unwrap().to_le_bytes());
        fields.extend(u16::try_from(name.len()).unwrap().to_le_bytes());
        fields.extend(0_u16.to_le_bytes()); // extra length
        let offset = u32::try_from(output.len()).unwrap();
        output.extend(0x0403_4b50_u32.to_le_bytes());
        output.extend(20_u16.to_le_bytes());
        output.extend(&fields);
        output.extend(name.as_bytes());
        output.extend(bytes);
        central.extend(0x0201_4b50_u32.to_le_bytes());
        central.extend(20_u16.to_le_bytes()); // made by MS-DOS
        central.extend(20_u16.to_le_bytes());
        central.extend(&fields);
        central.extend([0; 10]); // comment, disk, internal and external attributes
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = u32::try_from(output.len()).unwrap();
    let count = u16::try_from(entries.len()).unwrap();
    output.extend(&central);
    output.extend(0x0605_4b50_u32.to_le_bytes());
    output.extend([0; 4]);
    output.extend(count.to_le_bytes());
    output.extend(count.to_le_bytes());
    output.extend(u32::try_from(central.len()).unwrap().to_le_bytes());
    output.extend(start.to_le_bytes());
    output.extend(0_u16.to_le_bytes());
    output
}

fn fat(slices: &[(u32, &[u8])]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(0xCAFE_BABE_u32.to_be_bytes());
    bytes.extend(u32::try_from(slices.len()).unwrap().to_be_bytes());
    let mut offset = 4096_u32;
    let mut data = Vec::new();
    for (cpu, slice) in slices {
        bytes.extend(cpu.to_be_bytes());
        bytes.extend(0_u32.to_be_bytes());
        bytes.extend(offset.to_be_bytes());
        bytes.extend(u32::try_from(slice.len()).unwrap().to_be_bytes());
        bytes.extend(12_u32.to_be_bytes());
        data.push((offset, *slice));
        offset += 4096;
    }
    for (offset, slice) in data {
        bytes.resize(offset as usize, 0);
        bytes.extend(slice);
    }
    bytes
}

/// A complete candidate for every required manifest asset.
struct Fixture {
    directory: tempfile::TempDir,
    assets: PathBuf,
    evidence: PathBuf,
    manifest: Manifest,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let assets = directory.path().join("assets");
        let evidence = directory.path().join("evidence");
        fs::create_dir_all(&assets).unwrap();
        fs::create_dir_all(&evidence).unwrap();
        let scripts = directory.path().join("scripts");
        fs::create_dir_all(&scripts).unwrap();
        fs::write(scripts.join("web_smoke.mjs"), b"editor fixture").unwrap();
        fs::write(scripts.join("hem_browser_smoke.mjs"), b"module fixture").unwrap();
        let fixture = Self {
            directory,
            assets,
            evidence,
            manifest: manifest(),
        };
        for target in fixture.manifest.targets.iter().filter(|t| t.required) {
            if target.runtime.system == System::Browser {
                fixture.write_browser(target);
            } else {
                fixture.write_native(target);
            }
        }
        fixture.write_universal();
        fixture.refresh_checksums();
        fixture
    }

    fn native_files(target: &Target) -> Files {
        let windows = target.runtime.system == System::Windows;
        let executable = if windows { "hiewbie.exe" } else { "hiewbie" };
        let mut files = Files::from([
            (
                executable.into(),
                format!("{} executable", target.triple).into_bytes(),
            ),
            ("LICENSE".into(), b"MIT".to_vec()),
            ("README.txt".into(), b"hiewbie".to_vec()),
            ("notices/crossterm/LICENSE".into(), b"MIT".to_vec()),
        ]);
        for helper in &target.build.helpers {
            files.insert(
                helper.file.clone(),
                format!("{} helper", target.triple).into_bytes(),
            );
        }
        let identity = json!({
            "target": target.triple,
            "source_commit": COMMIT,
            "sha256": sha256(&files[executable]),
            "size": files[executable].len(),
        });
        let record = json!({
            "schema_version": 1,
            "version": VERSION,
            "identity": identity,
            "baseline_id": target.runtime.id,
            "build_inputs": {"rustc": "generated"},
            "files": recorded(&files, true),
        });
        files.insert("package.json".into(), serde_json::to_vec(&record).unwrap());
        files
    }

    fn write_native(&self, target: &Target) {
        let files = Self::native_files(target);
        self.write_native_files(target, &files);
        let executable = files
            .get("hiewbie")
            .or_else(|| files.get("hiewbie.exe"))
            .unwrap();
        let identity = json!({
            "target": target.triple,
            "source_commit": COMMIT,
            "sha256": sha256(executable),
            "size": executable.len(),
        });
        write_json(
            &self.evidence.join(format!("{}.json", target.triple)),
            &json!({
                "schema_version": 1,
                "identity": identity,
                "state": "runtime-verified",
                "build": null,
                "inspection": null,
                "runtime": {
                    "identity": identity,
                    "baseline_id": target.runtime.id,
                    "environment": {
                        // The weakest class the target accepts.
                        "class": target.runtime.minimum_class,
                        "system": target.runtime.system,
                        "machine": target.runtime.machine,
                        "versions": hosted_versions(target),
                        "features": [],
                        "description": "generated fixture",
                    },
                    "checks": target.runtime.runtime_checks,
                    "verified_capabilities": [],
                    "minimum_runtime_tested": true,
                    "log_ref": "generated",
                    "passed": true,
                },
            }),
        );
        self.write_hardware_replay(target, executable);
        if target.runtime.system == System::Windows {
            self.write_windows_replay(target, &files);
        }
    }

    fn write_windows_replay(&self, target: &Target, files: &Files) {
        let archive = fs::read(self.assets.join(asset_name(&target.artifact_template))).unwrap();
        let x64 = target.runtime.machine == "x86_64";
        let mut scenarios: Vec<_> = windows::COMMON.split_ascii_whitespace().collect();
        if !x64 {
            scenarios.extend(windows::VT.split_ascii_whitespace());
        }
        scenarios.extend(
            "one.bin one.bin one.bin restore.bin restore.bin discard.bin discard.bin \
             history.bin history.bin modes.bin reverse.bin reverse.bin all.bin all.bin \
             section.bin pe32.bin pe32.bin pe64.bin pe64.bin find.bin cp866.bin"
                .split_ascii_whitespace(),
        );
        write_json(
            &self
                .evidence
                .join("windows-archive")
                .join(format!("{}.json", target.triple)),
            &json!({
                "target": target.triple,
                "source_commit": COMMIT,
                "archive_sha256": sha256(&archive),
                "sha256": sha256(&files["hiewbie.exe"]),
                "helper_sha256": sha256(&files["hiewbie-hem-host.exe"]),
                "version": VERSION,
                "machine": target.runtime.machine,
                "os_build": target.runtime.minimum_versions["build"].parse::<u32>().unwrap(),
                "scenario_profile": if x64 { "Windows1809Minimum" } else { "Full" },
                "scenarios": scenarios,
                "host_inspection": "passed",
                "helper_edit": "passed",
                "passed": true,
            }),
        );
    }

    fn write_hardware_replay(&self, target: &Target, executable: &[u8]) {
        let Some(replay) = &target.runtime.hardware_replay else {
            return;
        };
        let archive = fs::read(self.assets.join(asset_name(&target.artifact_template))).unwrap();
        write_json(
            &self
                .evidence
                .join(HARDWARE_REPLAY)
                .join(format!("{}.json", target.triple)),
            &json!({
                "source_commit": COMMIT,
                "target": target.triple,
                "runner": replay.runner,
                "class": replay.minimum_class,
                "versions": runner_versions(target),
                "sha256": sha256(executable),
                "archive_sha256": sha256(&archive),
                "checks": target.runtime.runtime_checks,
                "description": "generated fixture",
                "passed": true,
            }),
        );
    }

    fn write_native_files(&self, target: &Target, files: &Files) {
        let name = asset_name(&target.artifact_template);
        let zip = name.ends_with(".zip");
        let stem = name
            .strip_suffix(if zip { ".zip" } else { ".tar.gz" })
            .unwrap();
        fs::write(self.assets.join(&name), archive_bytes(zip, stem, files)).unwrap();
    }

    fn native_executable(&self, triple: &str) -> Vec<u8> {
        let target = self.manifest.target(triple).unwrap();
        let files = Self::native_files(target);
        files
            .get("hiewbie")
            .or_else(|| files.get("hiewbie.exe"))
            .unwrap()
            .clone()
    }

    fn universal(&self) -> &SupplementalArtifact {
        self.manifest
            .supplemental_artifacts
            .iter()
            .find(|supplement| supplement.required)
            .unwrap()
    }

    fn universal_files(&self, slices: &[(u32, &[u8])]) -> Files {
        let supplement = self.universal();
        let name = asset_name(&supplement.artifact_template);
        let mut files = Files::from([
            ("hiewbie".into(), fat(slices)),
            (
                "hiewbie-hem-portable-host".into(),
                fat(&[
                    (0x0100_000C, b"ARM64 helper slice"),
                    (0x0100_0007, b"Intel helper slice"),
                ]),
            ),
            ("README.txt".into(), b"hiewbie universal".to_vec()),
            ("notices/crossterm/LICENSE".into(), b"MIT".to_vec()),
        ]);
        let inputs: Vec<_> = supplement
            .inputs
            .iter()
            .map(|triple| {
                let target = self.manifest.target(triple).unwrap();
                let cpu = macho_cpu(&target.runtime.machine).unwrap();
                // A fixture may omit a slice to test that the verifier notices.
                let slice = slices
                    .iter()
                    .find(|(id, _)| *id == cpu)
                    .map(|(_, slice)| *slice);
                let helper = &target.build.helpers[0].file;
                let helper_slice = match target.runtime.machine.as_str() {
                    "aarch64" => &b"ARM64 helper slice"[..],
                    "x86_64" => &b"Intel helper slice"[..],
                    other => panic!("missing universal helper fixture for {other}"),
                };
                json!({
                    "target": triple,
                    "source_commit": COMMIT,
                    "sha256": sha256(&self.native_executable(triple)),
                    "slice_sha256": sha256(slice.unwrap_or_default()),
                    "slice_inspection": "complete",
                    "helper_sha256": sha256(&Self::native_files(target)[helper]),
                    "helper_slice_sha256": sha256(helper_slice),
                    "helper_slice_inspection": "complete",
                })
            })
            .collect();
        let record = json!({
            "schema_version": 1,
            "kind": UNIVERSAL_KIND,
            "source": {
                "commit": COMMIT,
                "version": VERSION,
                "target": UNIVERSAL,
                "artifact": name,
                "inputs": inputs,
            },
            "signing": {"notarization_status": "Accepted"},
            "minimum_runtime_verified": false,
            "files": recorded(&files, false),
        });
        files.insert("package.json".into(), serde_json::to_vec(&record).unwrap());
        files
    }

    fn complete_universal_files(&self) -> Files {
        self.universal_files(&[
            (0x0100_000C, &b"signed arm64 slice"[..]),
            (0x0100_0007, &b"signed x86_64 slice"[..]),
        ])
    }

    fn write_universal(&self) {
        self.write_universal_files(&self.complete_universal_files());
    }

    fn edit_universal(&self, edit: impl FnOnce(&mut Files, &mut Value)) {
        let mut files = self.complete_universal_files();
        let mut record: Value = serde_json::from_slice(&files["package.json"]).unwrap();
        files.remove("package.json");
        edit(&mut files, &mut record);
        record["files"] = recorded(&files, false);
        files.insert("package.json".into(), serde_json::to_vec(&record).unwrap());
        self.write_universal_files(&files);
        self.refresh_checksums();
    }

    fn write_universal_files(&self, files: &Files) {
        let supplement = self.universal();
        let name = asset_name(&supplement.artifact_template);
        let stem = name.strip_suffix(".tar.gz").unwrap();
        let archive = tar_gz(stem, files);
        let archive_sha256 = sha256(&archive);
        fs::write(self.assets.join(&name), archive).unwrap();
        for triple in &supplement.inputs {
            let target = self.manifest.target(triple).unwrap();
            write_json(
                &self.evidence.join(UNIVERSAL).join(format!("{triple}.json")),
                &json!({
                    "source_commit": COMMIT,
                    "target": triple,
                    "class": target.runtime.minimum_class,
                    "macos_version": hosted_macos(target),
                    "sha256": sha256(&files["hiewbie"]),
                    // A fixture may omit the helper to test that the verifier notices.
                    "helper_sha256": files
                        .get("hiewbie-hem-portable-host")
                        .map(|helper| sha256(helper))
                        .unwrap_or_default(),
                    "archive_sha256": archive_sha256,
                    "help_version_capabilities_pty": "passed",
                    "host_inspection": "passed",
                    "minimum_runtime_tested": true,
                }),
            );
        }
    }

    fn browser_files(target: &Target) -> Files {
        let mut files = Files::from([
            ("hiewbie_web.wasm".into(), b"\0asm\x01\0\0\0module".to_vec()),
            (
                "hiewbie_hem_browser.wasm".into(),
                b"\0asm\x01\0\0\0hem".to_vec(),
            ),
            (
                "build-info.json".into(),
                serde_json::to_vec(&json!({
                    "commit": COMMIT, "channel": BROWSER_CHANNEL, "legacy_hem": true
                }))
                .unwrap(),
            ),
            ("LICENSE".into(), b"MIT".to_vec()),
            ("THIRD_PARTY_NOTICES.md".into(), b"notices".to_vec()),
            (
                "notices/dependencies.txt".into(),
                b"wasm-bindgen 0.2".to_vec(),
            ),
            (
                "notices/inventory.json".into(),
                serde_json::to_vec(&json!({
                    "application": "hiewbie-web",
                    "target": target.triple,
                    "registry_packages": [{
                        "package": "wasm-bindgen",
                        "version": "0.2.0",
                        "locked_source": "registry+example",
                        "notices": ["notices/wasm-bindgen-0.2.0/LICENSE-MIT"],
                    }],
                }))
                .unwrap(),
            ),
            (
                "notices/wasm-bindgen-0.2.0/LICENSE-MIT".into(),
                b"MIT".to_vec(),
            ),
        ]);
        let contract: Value =
            serde_json::from_str(include_str!("../../../build/browser-replay.json")).unwrap();
        for key in ["editor_assets", "hem_assets", "fixed_notices"] {
            for name in contract[key].as_array().unwrap() {
                files
                    .entry(name.as_str().unwrap().to_owned())
                    .or_insert_with(|| b"asset".to_vec());
            }
        }
        files
    }

    fn write_browser(&self, target: &Target) {
        self.write_browser_files(target, &Self::browser_files(target));
    }

    fn write_browser_files(&self, target: &Target, files: &Files) {
        let archive = stored_zip(files);
        let minimum = &target.runtime.minimum_versions["chrome"];
        let build: Value = serde_json::from_slice(&files["build-info.json"]).unwrap();
        let checks = [
            "portable_workflow",
            "static_only",
            "host-inspection",
            "shared-p0",
            "portable_plugin",
            "crypt_trace",
            "file_set_workflow",
            "hem_plugin_recovery",
            "legacy_hem",
        ];
        let outcomes: BTreeMap<_, _> = checks.iter().map(|name| (name, true)).collect();
        for (file, version) in [
            (CURRENT_BROWSER, "143.0.7499.40"),
            (MINIMUM_BROWSER, minimum.as_str()),
        ] {
            write_json(
                &self.evidence.join(file),
                &json!({
                    "schema": 1,
                    "artifact": {
                        "name": "hiewbie-web.zip",
                        "sha256": sha256(&archive),
                        "size": archive.len(),
                        "build": build,
                        "asset_count": files.len(),
                        "notice_count": files.keys().filter(|name| name.starts_with("notices/")).count(),
                        "notice_packages": 1,
                    },
                    "fixture": {
                        "id": "packaged-browser-replay-v1",
                        "path": "scripts/web_smoke.mjs",
                        "sha256": sha256(b"editor fixture"),
                        "required_checks": checks,
                    },
                    "hem_fixture": {
                        "id": "packaged-original-hem-replay-v1",
                        "path": "scripts/hem_browser_smoke.mjs",
                        "sha256": sha256(b"module fixture"),
                        "required_checks": ["legacy_hem", "hem_plugin_recovery"],
                    },
                    "environment": {"system": "Linux", "machine": "x86_64"},
                    "hem_evidence": {
                        "PeEntryPointHere 1.05": {"sha256": sha256(b"pe"), "size": 2},
                        "XorBlock 1.00": {"sha256": sha256(b"xor"), "size": 3},
                        "HIEWBIE_HEM_PE_INPUT": {"sha256": sha256(b"input"), "size": 5},
                        "HIEWBIE_HEM_XOR_INPUT": {"sha256": sha256(b"raw"), "size": 3},
                    },
                    "browser": {
                        "family": "Google Chrome", "version": version,
                        "process_sandbox": if file == CURRENT_BROWSER {
                            "browser-default"
                        } else {
                            "disabled-for-unprivileged-runner"
                        }
                    },
                    "result": {
                        "status": "passed",
                        "exit_code": 0,
                        "checks": outcomes,
                        "replays": {
                            "editor": {"status": "passed", "exit_code": 0},
                            "legacy_hem": {"status": "passed", "exit_code": 0},
                        },
                    },
                }),
            );
        }
        fs::write(
            self.assets.join(asset_name(&target.artifact_template)),
            archive,
        )
        .unwrap();
    }

    fn refresh_checksums(&self) {
        let mut lines = String::new();
        let mut names: Vec<_> = fs::read_dir(&self.assets)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != CHECKSUMS)
            .collect();
        names.sort();
        for name in names {
            let bytes = fs::read(self.assets.join(&name)).unwrap();
            lines.push_str(&format!("{}  {name}\n", sha256(&bytes)));
        }
        fs::write(self.assets.join(CHECKSUMS), lines).unwrap();
    }

    fn edit_json(&self, path: &Path, edit: impl FnOnce(&mut Value)) {
        let mut value: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        edit(&mut value);
        write_json(path, &value);
    }

    fn verify(&self) -> Result<(Value, Vec<String>)> {
        let mut checked = Vec::new();
        let summary = verify(
            self.directory.path(),
            &self.manifest,
            &Request {
                commit: COMMIT,
                assets: &self.assets,
                evidence: &self.evidence,
            },
            &mut |package: NativePackage<'_>| {
                assert!(package.archive.is_file() && package.evidence.is_file());
                assert_eq!(
                    package.executable,
                    format!("{} executable", package.target.triple).as_bytes()
                );
                let helper = format!("{} helper", package.target.triple);
                assert_eq!(
                    package.helper,
                    (!package.target.build.helpers.is_empty()).then_some(helper.as_bytes())
                );
                checked.push(package.target.triple.clone());
                Ok(())
            },
        )?;
        Ok((summary, checked))
    }

    fn error(&self) -> String {
        self.verify().unwrap_err().to_string()
    }
}

#[test]
fn a_complete_candidate_passes_and_rebuilds_every_native_package() {
    let fixture = Fixture::new();
    let (summary, checked) = fixture.verify().unwrap();
    let native: Vec<_> = fixture
        .manifest
        .targets
        .iter()
        .filter(|target| target.required && target.runtime.system != System::Browser)
        .map(|target| target.triple.clone())
        .collect();
    let mut checked_sorted = checked.clone();
    checked_sorted.sort();
    let mut native_sorted = native.clone();
    native_sorted.sort();
    assert_eq!(checked_sorted, native_sorted);
    assert_eq!(native.len(), 9);
    let assets = summary["assets"].as_array().unwrap();
    assert_eq!(assets.len(), 11);
    let kinds: Vec<_> = assets
        .iter()
        .map(|asset| asset["verified"]["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds.iter().filter(|kind| **kind == "native").count(), 9);
    assert!(kinds.contains(&"universal") && kinds.contains(&"browser"));
    assert_eq!(*kinds.last().unwrap(), "universal");
}

#[test]
fn missing_and_unexpected_assets_fail_the_inventory() {
    let fixture = Fixture::new();
    let name = asset_name(&fixture.manifest.targets[6].artifact_template);
    fs::remove_file(fixture.assets.join(&name)).unwrap();
    let error = fixture.error();
    assert!(
        error.contains("lacks required assets") && error.contains(&name),
        "{error}"
    );

    let fixture = Fixture::new();
    fs::write(fixture.assets.join("hiewbie-0.0.1-extra.zip"), b"extra").unwrap();
    assert!(
        fixture
            .error()
            .contains("unexpected assets: hiewbie-0.0.1-extra.zip")
    );

    let fixture = Fixture::new();
    fs::remove_file(fixture.assets.join(CHECKSUMS)).unwrap();
    assert!(fixture.error().contains(CHECKSUMS));
}

#[test]
fn checksum_lists_must_match_every_asset_exactly() {
    let fixture = Fixture::new();
    let name = asset_name(&fixture.manifest.targets[0].artifact_template);
    let mut bytes = fs::read(fixture.assets.join(&name)).unwrap();
    bytes.push(0);
    fs::write(fixture.assets.join(&name), bytes).unwrap();
    let error = fixture.error();
    assert!(
        error.contains(&format!("{CHECKSUMS} digest for {name}")),
        "{error}"
    );

    let fixture = Fixture::new();
    let list = fs::read_to_string(fixture.assets.join(CHECKSUMS)).unwrap();
    let shorter: String = list
        .lines()
        .skip(1)
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(fixture.assets.join(CHECKSUMS), shorter).unwrap();
    assert!(fixture.error().contains("must list exactly"));

    let fixture = Fixture::new();
    fs::write(fixture.assets.join(CHECKSUMS), list.replacen("  ", " *", 1)).unwrap();
    assert!(fixture.error().contains("malformed"));
}

fn rewrite_package_record(fixture: &Fixture, triple: &str, edit: impl FnOnce(&mut Value)) {
    let target = fixture.manifest.target(triple).unwrap();
    let mut files = Fixture::native_files(target);
    let mut record: Value = serde_json::from_slice(&files["package.json"]).unwrap();
    edit(&mut record);
    files.insert("package.json".into(), serde_json::to_vec(&record).unwrap());
    fixture.write_native_files(target, &files);
    fixture.refresh_checksums();
}

#[test]
fn both_windows_zips_need_their_own_extracted_replays() {
    for triple in ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"] {
        let fixture = Fixture::new();
        let path = fixture
            .evidence
            .join("windows-archive")
            .join(format!("{triple}.json"));
        let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(fixture.error().contains("windows-archive"));
        for field in [
            "target",
            "source_commit",
            "archive_sha256",
            "sha256",
            "helper_sha256",
            "version",
            "machine",
            "scenario_profile",
            "host_inspection",
            "helper_edit",
            "os_build",
            "scenarios",
            "passed",
        ] {
            let mut bad = original.clone();
            bad[field] = match field {
                "passed" => json!(false),
                "os_build" => json!(99999),
                "scenarios" => {
                    let mut cases = original["scenarios"].clone();
                    cases.as_array_mut().unwrap().pop();
                    cases
                }
                _ => json!("wrong"),
            };
            write_json(&path, &bad);
            assert!(
                fixture.error().contains("windows-archive"),
                "{triple} {field}"
            );
        }
    }
}

#[test]
fn repeated_launches_cannot_replace_required_windows_scenarios() {
    let fixture = Fixture::new();
    for (triple, required) in [
        ("x86_64-pc-windows-msvc", "nes-cartridge.nes"),
        ("aarch64-pc-windows-msvc", "vt-crypt.bin"),
    ] {
        let path = fixture
            .evidence
            .join("windows-archive")
            .join(format!("{triple}.json"));
        let original: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut bad = original.clone();
        let index = bad["scenarios"]
            .as_array()
            .unwrap()
            .iter()
            .position(|case| case == required)
            .unwrap();
        bad["scenarios"][index] = json!("workflow.bin");
        write_json(&path, &bad);
        assert!(fixture.error().contains("windows-archive"));
        write_json(&path, &original);
    }
}

#[test]
fn repackaging_windows_invalidates_the_extracted_run_even_for_the_same_executable() {
    let fixture = Fixture::new();
    rewrite_package_record(&fixture, "x86_64-pc-windows-msvc", |record| {
        record["build_inputs"]["linker"] = json!("changed provenance");
    });
    assert!(fixture.error().contains("windows-archive"));
}

#[test]
fn packages_with_another_cpu_version_or_commit_are_rejected() {
    let fixture = Fixture::new();
    rewrite_package_record(&fixture, "x86_64-unknown-linux-gnu", |record| {
        record["identity"]["target"] = json!("aarch64-unknown-linux-gnu");
    });
    let error = fixture.error();
    assert!(
        error.contains("holds an executable for aarch64-unknown-linux-gnu"),
        "{error}"
    );

    let fixture = Fixture::new();
    rewrite_package_record(&fixture, "x86_64-pc-windows-msvc", |record| {
        record["version"] = json!("0.0.9");
    });
    assert!(fixture.error().contains("built as version 0.0.9"));

    let fixture = Fixture::new();
    rewrite_package_record(&fixture, "aarch64-unknown-freebsd", |record| {
        record["identity"]["source_commit"] = json!(OTHER_COMMIT);
    });
    assert!(
        fixture
            .error()
            .contains(&format!("was built from {OTHER_COMMIT}"))
    );
}

#[test]
fn a_missing_notice_or_unrecorded_file_fails_the_package() {
    let fixture = Fixture::new();
    let target = fixture.manifest.target("x86_64-unknown-linux-gnu").unwrap();
    let mut files = Fixture::native_files(target);
    files.remove("notices/crossterm/LICENSE");
    fixture.write_native_files(target, &files);
    fixture.refresh_checksums();
    assert!(
        fixture
            .error()
            .contains("lacks recorded file notices/crossterm/LICENSE")
    );

    let fixture = Fixture::new();
    let target = fixture.manifest.target("aarch64-pc-windows-msvc").unwrap();
    let mut files = Fixture::native_files(target);
    files.insert("hiew32.ini".into(), b"[HiewIni]".to_vec());
    fixture.write_native_files(target, &files);
    fixture.refresh_checksums();
    assert!(fixture.error().contains("unrecorded file hiew32.ini"));

    // Both Windows archives must carry the HEM helper their manifest rows name.
    for triple in ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"] {
        let fixture = Fixture::new();
        let target = fixture.manifest.target(triple).unwrap();
        let mut files = Fixture::native_files(target);
        files.remove("hiewbie-hem-host.exe");
        fixture.write_native_files(target, &files);
        fixture.refresh_checksums();
        assert!(
            fixture
                .error()
                .contains("lacks recorded file hiewbie-hem-host.exe"),
            "{triple}"
        );
    }

    let fixture = Fixture::new();
    let target = fixture.manifest.target("wasm32-unknown-unknown").unwrap();
    let mut files = Fixture::browser_files(target);
    files.remove("notices/wasm-bindgen-0.2.0/LICENSE-MIT");
    fixture.write_browser_files(target, &files);
    fixture.refresh_checksums();
    assert!(
        fixture
            .error()
            .contains("lacks notices/wasm-bindgen-0.2.0/LICENSE-MIT")
    );
}

#[test]
fn skipped_or_stale_native_evidence_cannot_qualify_a_package() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.evidence.join("riscv64gc-unknown-linux-gnu.json")).unwrap();
    assert!(
        fixture
            .error()
            .contains("lacks riscv64gc-unknown-linux-gnu.json")
    );

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture.evidence.join("x86_64-apple-darwin.json"),
        |evidence| {
            evidence["state"] = json!("inspected");
        },
    );
    assert!(
        fixture
            .error()
            .contains("no passing minimum-runtime result")
    );

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture.evidence.join("x86_64-apple-darwin.json"),
        |evidence| {
            evidence["runtime"]["minimum_runtime_tested"] = json!(false);
        },
    );
    assert!(
        fixture
            .error()
            .contains("no passing minimum-runtime result")
    );

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture.evidence.join("x86_64-unknown-freebsd.json"),
        |evidence| {
            evidence["identity"]["source_commit"] = json!(OTHER_COMMIT);
        },
    );
    assert!(fixture.error().contains("is stale"));

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture.evidence.join("x86_64-unknown-freebsd.json"),
        |evidence| {
            evidence["identity"]["sha256"] = json!("c".repeat(64));
        },
    );
    assert!(fixture.error().contains("describes a different executable"));
}

#[test]
fn the_deep_package_check_decides_after_the_records_agree() {
    let fixture = Fixture::new();
    let error = verify(
        fixture.directory.path(),
        &fixture.manifest,
        &Request {
            commit: COMMIT,
            assets: &fixture.assets,
            evidence: &fixture.evidence,
        },
        &mut |package: NativePackage<'_>| {
            if package.target.triple == "aarch64-unknown-linux-gnu" {
                return Err("archive differs from the inspected executable".into());
            }
            Ok(())
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("archive differs"));
}

#[test]
fn universal_helper_slice_order_is_independent_of_editor_and_input_order() {
    let fixture = Fixture::new();
    fixture.edit_universal(|files, _| {
        files.insert(
            "hiewbie-hem-portable-host".into(),
            fat(&[
                (0x0100_0007, b"Intel helper slice"),
                (0x0100_000C, b"ARM64 helper slice"),
            ]),
        );
    });
    fixture.verify().unwrap();
}

#[test]
fn each_universal_input_needs_the_complete_helper_record() {
    for field in [
        "helper_sha256",
        "helper_slice_sha256",
        "helper_slice_inspection",
        "slice_inspection",
    ] {
        let fixture = Fixture::new();
        fixture.edit_universal(|_, record| {
            record["source"]["inputs"][0]
                .as_object_mut()
                .unwrap()
                .remove(field);
        });
        let error = fixture.error();
        assert!(
            error.contains("invalid package.json") && error.contains(field),
            "{error}"
        );
    }
}

#[test]
fn universal_helper_must_match_each_thin_input_and_signed_slice() {
    for (field, expected) in [
        (
            "helper_sha256",
            "is not the packaged x86_64-apple-darwin helper",
        ),
        (
            "helper_slice_sha256",
            "x86_64-apple-darwin helper slice differs",
        ),
        (
            "helper_slice_inspection",
            "incomplete x86_64-apple-darwin helper slice inspection",
        ),
        (
            "slice_inspection",
            "incomplete x86_64-apple-darwin editor slice inspection",
        ),
    ] {
        let fixture = Fixture::new();
        fixture.edit_universal(|_, record| {
            record["source"]["inputs"][1][field] = json!("c".repeat(64));
        });
        let error = fixture.error();
        assert!(error.contains(expected), "{field}: {error}");
    }
}

#[test]
fn passing_whole_helper_replays_do_not_replace_the_architecture_checks() {
    // Rebuild the manifest, archive, checksums and both runtime records so
    // only the helper's per-architecture check can catch the difference.
    let arm = (0x0100_000C, &b"ARM64 helper slice"[..]);
    let intel = (0x0100_0007, &b"Intel helper slice"[..]);
    for (slices, expected) in [
        (
            vec![(arm.0, &b"other helper slice"[..]), intel],
            "aarch64-apple-darwin helper slice differs",
        ),
        (vec![arm], "lacks the x86_64-apple-darwin helper slice"),
        (
            vec![arm, arm, intel],
            "repeats the aarch64-apple-darwin slice",
        ),
        (vec![arm, intel, (1234, intel.1)], "slice for CPU type"),
    ] {
        let fixture = Fixture::new();
        fixture.edit_universal(|files, _| {
            files.insert("hiewbie-hem-portable-host".into(), fat(&slices));
        });
        let error = fixture.error();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn universal_slices_inputs_and_runtimes_must_match() {
    let fixture = Fixture::new();
    let mut files = fixture.universal_files(&[
        (0x0100_000C, &b"signed arm64 slice"[..]),
        (0x0100_0007, &b"signed x86_64 slice"[..]),
    ]);
    files.insert(
        "hiewbie".into(),
        fat(&[
            (0x0100_000C, &b"another arm64 slice"[..]),
            (0x0100_0007, &b"signed x86_64 slice"[..]),
        ]),
    );
    let mut record: Value = serde_json::from_slice(&files["package.json"]).unwrap();
    record["files"]["hiewbie"] =
        json!({"size": files["hiewbie"].len(), "sha256": sha256(&files["hiewbie"])});
    files.insert("package.json".into(), serde_json::to_vec(&record).unwrap());
    fixture.write_universal_files(&files);
    fixture.refresh_checksums();
    let error = fixture.error();
    assert!(
        error.contains("universal aarch64-apple-darwin slice differs"),
        "{error}"
    );

    let fixture = Fixture::new();
    let files = fixture.universal_files(&[
        (0x0100_000C, &b"signed arm64 slice"[..]),
        (0x0100_0007, &b"x"[..]),
    ]);
    let mut record: Value = serde_json::from_slice(&files["package.json"]).unwrap();
    record["source"]["inputs"][1]["sha256"] = json!("d".repeat(64));
    let mut files = files;
    files.insert("package.json".into(), serde_json::to_vec(&record).unwrap());
    fixture.write_universal_files(&files);
    fixture.refresh_checksums();
    assert!(
        fixture
            .error()
            .contains("is not the packaged x86_64-apple-darwin executable")
    );

    let fixture = Fixture::new();
    let files = fixture.universal_files(&[(0x0100_000C, &b"signed arm64 slice"[..])]);
    fixture.write_universal_files(&files);
    fixture.refresh_checksums();
    assert!(
        fixture
            .error()
            .contains("lacks the x86_64-apple-darwin slice")
    );

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture
            .evidence
            .join(UNIVERSAL)
            .join("aarch64-apple-darwin.json"),
        |runtime| runtime["minimum_runtime_tested"] = json!(false),
    );
    assert!(fixture.error().contains("no passing run on macOS"));

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture
            .evidence
            .join(UNIVERSAL)
            .join("x86_64-apple-darwin.json"),
        |runtime| runtime["macos_version"] = json!("26.1"),
    );
    assert!(fixture.error().contains("no passing run on macOS"));

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture
            .evidence
            .join(UNIVERSAL)
            .join("aarch64-apple-darwin.json"),
        |runtime| runtime["macos_version"] = json!("14.8.3"),
    );
    assert!(fixture.error().contains("no passing run on macOS"));

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture
            .evidence
            .join(UNIVERSAL)
            .join("x86_64-apple-darwin.json"),
        |runtime| runtime["source_commit"] = json!(OTHER_COMMIT),
    );
    assert!(
        fixture
            .error()
            .contains("universal evidence for x86_64-apple-darwin is stale")
    );

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture
            .evidence
            .join(UNIVERSAL)
            .join("x86_64-apple-darwin.json"),
        |runtime| runtime["archive_sha256"] = json!("e".repeat(64)),
    );
    assert!(fixture.error().contains("describes another archive"));

    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture
            .evidence
            .join(UNIVERSAL)
            .join("aarch64-apple-darwin.json"),
        |runtime| runtime["helper_sha256"] = json!("f".repeat(64)),
    );
    assert!(
        fixture
            .error()
            .contains("universal evidence for aarch64-apple-darwin replayed another HEM helper")
    );

    let fixture = Fixture::new();
    let mut files = fixture.universal_files(&[
        (0x0100_000C, &b"signed arm64 slice"[..]),
        (0x0100_0007, &b"signed x86_64 slice"[..]),
    ]);
    files.remove("hiewbie-hem-portable-host");
    let mut record: Value = serde_json::from_slice(&files["package.json"]).unwrap();
    record["files"]
        .as_object_mut()
        .unwrap()
        .remove("hiewbie-hem-portable-host");
    files.insert("package.json".into(), serde_json::to_vec(&record).unwrap());
    fixture.write_universal_files(&files);
    fixture.refresh_checksums();
    assert!(fixture.error().contains("lacks hiewbie-hem-portable-host"));
}

#[test]
fn inspection_is_required_on_universal_slices_and_both_browser_versions() {
    for triple in ["x86_64-apple-darwin", "aarch64-apple-darwin"] {
        let fixture = Fixture::new();
        fixture.edit_json(
            &fixture
                .evidence
                .join(UNIVERSAL)
                .join(format!("{triple}.json")),
            |record| record["host_inspection"] = json!("skipped"),
        );
        assert!(fixture.error().contains("has no passing run"));
    }
    for browser in [MINIMUM_BROWSER, CURRENT_BROWSER] {
        for check in ["host-inspection", "shared-p0"] {
            let fixture = Fixture::new();
            fixture.edit_json(&fixture.evidence.join(browser), |report| {
                report["fixture"]["required_checks"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|name| name != check);
            });
            assert!(fixture.error().contains("has no passing browser replay"));
            let fixture = Fixture::new();
            fixture.edit_json(&fixture.evidence.join(browser), |report| {
                report["result"]["checks"][check] = json!(false);
            });
            assert!(fixture.error().contains("has no passing browser replay"));
        }
    }
}

#[test]
fn browser_archives_need_their_commit_and_both_passing_reports() {
    let fixture = Fixture::new();
    fixture.edit_json(&fixture.evidence.join(MINIMUM_BROWSER), |report| {
        report["result"]["checks"]["static_only"] = json!(false);
    });
    assert!(
        fixture
            .error()
            .contains("browser-minimum.json has no passing browser replay")
    );

    let fixture = Fixture::new();
    fixture.edit_json(&fixture.evidence.join(MINIMUM_BROWSER), |report| {
        report["browser"]["version"] = json!("143.0.7499.40");
    });
    assert!(fixture.error().contains("not the selected minimum"));

    let fixture = Fixture::new();
    fixture.edit_json(&fixture.evidence.join(CURRENT_BROWSER), |report| {
        report["artifact"]["build"]["commit"] = json!(OTHER_COMMIT);
    });
    assert!(fixture.error().contains("browser-current.json is stale"));

    let fixture = Fixture::new();
    let target = fixture.manifest.target("wasm32-unknown-unknown").unwrap();
    let mut files = Fixture::browser_files(target);
    files.insert(
        "build-info.json".into(),
        serde_json::to_vec(&json!({"commit": COMMIT, "channel": "development"})).unwrap(),
    );
    fixture.write_browser_files(target, &files);
    fixture.refresh_checksums();
    assert!(fixture.error().contains("is a development build"));

    let fixture = Fixture::new();
    fs::remove_file(fixture.evidence.join(CURRENT_BROWSER)).unwrap();
    assert!(fixture.error().contains("lacks browser-current.json"));
}

#[test]
fn current_chrome_needs_its_own_run_on_the_declared_host() {
    let fixture = Fixture::new();
    let current = fixture.evidence.join(CURRENT_BROWSER);
    let minimum = fixture.evidence.join(MINIMUM_BROWSER);
    fs::copy(&minimum, &current).unwrap();
    assert!(fixture.error().contains(CURRENT_BROWSER));
    fixture.edit_json(&current, |report| {
        report["browser"]["process_sandbox"] = json!("browser-default");
    });
    assert!(fixture.error().contains(CURRENT_BROWSER));

    for file in [CURRENT_BROWSER, MINIMUM_BROWSER] {
        for (field, value) in [
            ("/environment/system", "Darwin"),
            ("/environment/machine", "aarch64"),
            ("/browser/family", "Other"),
            ("/browser/process_sandbox", "unknown"),
            ("/artifact/build/channel", "development"),
        ] {
            reject_browser_change(file, |report| {
                *report.pointer_mut(field).unwrap() = json!(value);
            });
        }
        reject_browser_change(file, |report| {
            report["artifact"]["build"]["legacy_hem"] = json!(false);
        });
    }
    reject_browser_change(CURRENT_BROWSER, |report| {
        report["browser"]["process_sandbox"] = json!("disabled-for-unprivileged-runner");
    });
}

fn reject_browser_change(file: &str, change: impl FnOnce(&mut Value)) {
    let fixture = Fixture::new();
    fixture.edit_json(&fixture.evidence.join(file), change);
    assert!(fixture.error().contains(file));
}

#[test]
fn both_browser_reports_must_identify_the_checkout_fixtures() {
    for file in [CURRENT_BROWSER, MINIMUM_BROWSER] {
        for key in ["fixture", "hem_fixture"] {
            for field in ["path", "id", "sha256"] {
                reject_browser_change(file, |report| {
                    report[key][field] = json!(sha256(b"unrelated input"));
                });
            }
        }
        reject_browser_change(file, |report| {
            report.as_object_mut().unwrap().remove("hem_fixture");
        });
        reject_browser_change(file, |report| {
            report["hem_evidence"]
                .as_object_mut()
                .unwrap()
                .remove("XorBlock 1.00");
        });
        reject_browser_change(file, |report| {
            report["hem_evidence"]["HIEWBIE_HEM_PE_INPUT"]["size"] = json!(0);
        });
    }
    reject_browser_change(MINIMUM_BROWSER, |report| {
        report["hem_evidence"]["HIEWBIE_HEM_XOR_INPUT"]["sha256"] = json!(sha256(b"new"));
    });
}

#[test]
fn a_browser_summary_cannot_hide_a_failed_or_missing_replay() {
    for file in [CURRENT_BROWSER, MINIMUM_BROWSER] {
        for key in ["editor", "legacy_hem"] {
            reject_browser_change(file, |report| {
                report["result"]["replays"]
                    .as_object_mut()
                    .unwrap()
                    .remove(key);
            });
            reject_browser_change(file, |report| {
                report["result"]["replays"][key]["status"] = json!("timed_out");
            });
            reject_browser_change(file, |report| {
                report["result"]["replays"][key]["exit_code"] = json!(1);
            });
        }
    }
}

#[test]
fn a_shortened_browser_checklist_does_not_count_as_a_pass() {
    for file in [CURRENT_BROWSER, MINIMUM_BROWSER] {
        for check in [
            "crypt_trace",
            "file_set_workflow",
            "portable_plugin",
            "portable_workflow",
            "static_only",
            "legacy_hem",
            "hem_plugin_recovery",
        ] {
            reject_browser_change(file, |report| {
                report["fixture"]["required_checks"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|n| n != check);
                report["result"]["checks"]
                    .as_object_mut()
                    .unwrap()
                    .remove(check);
            });
        }
        reject_browser_change(file, |report| {
            report["hem_fixture"]["required_checks"] = json!(["legacy_hem", "legacy_hem"]);
        });
        reject_browser_change(file, |report| {
            report["result"]["checks"]["additional"] = json!(false);
        });
    }
}

/// Recompute both reports and the checksum list to exercise the content check.
fn browser_archive_error(change: impl FnOnce(&mut Files)) -> String {
    let fixture = Fixture::new();
    let target = fixture.manifest.target("wasm32-unknown-unknown").unwrap();
    let mut files = Fixture::browser_files(target);
    change(&mut files);
    fixture.write_browser_files(target, &files);
    fixture.refresh_checksums();
    fixture.error()
}

#[test]
fn release_browser_needs_a_complete_editor_and_hem_worker() {
    for path in [
        "index.html",
        "worker.mjs",
        "hem-worker.mjs",
        "hiewbie_hem_browser.wasm",
        "assets/OFL-IBM-Plex.txt",
        "notices/native-encodings/ICU-LICENSE.txt",
    ] {
        let error = browser_archive_error(|files| {
            files.remove(path).unwrap();
        });
        assert!(error.contains(path));
    }
    for path in ["hiewbie_web.wasm", "hiewbie_hem_browser.wasm"] {
        let error = browser_archive_error(|files| {
            files.insert(path.to_owned(), b"broken".to_vec());
        });
        assert!(error.contains(path));
    }
    let error = browser_archive_error(|files| {
        let build = files.get_mut("build-info.json").unwrap();
        let mut record: Value = serde_json::from_slice(build).unwrap();
        record["legacy_hem"] = json!(false);
        *build = serde_json::to_vec(&record).unwrap();
    });
    assert!(error.contains("legacy_hem"));
}

#[test]
fn browser_notices_are_complete_unique_and_attached_to_the_inventory() {
    for replacement in [
        "LICENSE",
        "notices/dependencies.txt",
        "notices/wasm-bindgen-0.2.0/LICENSE-MIT",
    ] {
        let error = browser_archive_error(|files| {
            let inventory = files.get_mut("notices/inventory.json").unwrap();
            let mut record: Value = serde_json::from_slice(inventory).unwrap();
            record["registry_packages"][0]["notices"]
                .as_array_mut()
                .unwrap()
                .push(json!(replacement));
            *inventory = serde_json::to_vec(&record).unwrap();
        });
        assert!(error.contains("notice"));
    }
    let error = browser_archive_error(|files| {
        files.insert("notices/extra".to_owned(), b"outside inventory".to_vec());
    });
    assert!(error.contains("unlisted browser notice"));
    for field in ["asset_count", "notice_count", "notice_packages"] {
        for file in [CURRENT_BROWSER, MINIMUM_BROWSER] {
            reject_browser_change(file, |report| {
                report["artifact"][field] = json!(0);
            });
        }
    }
}

#[test]
fn archive_readers_refuse_unsafe_or_ambiguous_content() {
    let traversal = Files::from([("../escape".into(), b"x".to_vec())]);
    assert!(archive::read_zip(&stored_zip(&traversal)).is_err());

    let mut builder =
        tar::Builder::new(GzBuilder::new().write(Vec::new(), flate2::Compression::fast()));
    let mut header = tar::Header::new_ustar();
    header.set_entry_type(tar::EntryType::Symlink);
    header.set_size(0);
    header.set_link_name("/etc/passwd").unwrap();
    builder
        .append_data(&mut header, "stem/hiewbie", &[][..])
        .unwrap();
    let link = builder.into_inner().unwrap().finish().unwrap();
    assert!(
        archive::read_tar_gz(&link)
            .unwrap_err()
            .to_string()
            .contains("not a regular file")
    );

    let files = Files::from([("a".into(), b"one".to_vec())]);
    let mut zip = stored_zip(&files);
    let position = zip.windows(3).position(|window| window == b"one").unwrap();
    zip[position] = b'O';
    assert!(
        archive::read_zip(&zip)
            .unwrap_err()
            .to_string()
            .contains("CRC")
    );
    let mut trailing = stored_zip(&files);
    trailing.push(0);
    assert!(archive::read_zip(&trailing).is_err());

    let slices = fat(&[(0x0100_000C, &b"slice"[..])]);
    assert_eq!(
        archive::fat_slices(&slices).unwrap(),
        vec![(0x0100_000C, &b"slice"[..])]
    );
    assert!(archive::fat_slices(&slices[..slices.len() - 1]).is_err());
    let mut overlapping = slices.clone();
    overlapping[16..20].copy_from_slice(&4_u32.to_be_bytes());
    assert!(archive::fat_slices(&overlapping).is_err());
}

#[test]
fn each_minimum_runtime_record_needs_its_selected_class() {
    // The fixture records the weakest accepted class, so RISC-V and FreeBSD
    // ARM64 pass as emulated, Linux and FreeBSD x64 as virtual machines.
    let fixture = Fixture::new();
    let (summary, _) = fixture.verify().unwrap();
    let class = |triple: &str| {
        summary["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|asset| asset["verified"]["target"] == triple)
            .map(|asset| asset["verified"]["runtime"]["class"].clone())
            .unwrap()
    };
    assert_eq!(class("riscv64gc-unknown-linux-gnu"), "emulated");
    assert_eq!(class("aarch64-unknown-freebsd"), "emulated");
    assert_eq!(class("x86_64-unknown-linux-gnu"), "virtual-machine");
    assert_eq!(class("x86_64-unknown-freebsd"), "virtual-machine");

    for (triple, weaker, selected) in [
        ("x86_64-unknown-linux-gnu", "emulated", "virtual-machine"),
        ("x86_64-unknown-freebsd", "emulated", "virtual-machine"),
        ("x86_64-pc-windows-msvc", "emulated", "virtual-machine"),
        ("aarch64-apple-darwin", "emulated", "virtual-machine"),
        ("aarch64-unknown-linux-gnu", "browser", "emulated"),
    ] {
        let fixture = Fixture::new();
        fixture.edit_json(&fixture.evidence.join(format!("{triple}.json")), |report| {
            report["runtime"]["environment"]["class"] = json!(weaker);
        });
        let error = fixture.error();
        assert!(
            error.contains(&format!(
                "evidence for {triple} ran {weaker}, weaker than the selected {selected} class"
            )),
            "{error}"
        );
    }

    // A stronger run than the selected class is accepted.
    let fixture = Fixture::new();
    fixture.edit_json(
        &fixture.evidence.join("riscv64gc-unknown-linux-gnu.json"),
        |report| report["runtime"]["environment"]["class"] = json!("native"),
    );
    fixture.verify().unwrap();
}

#[test]
fn hosted_macos_replays_are_virtual_machines_and_bare_metal_also_passes() {
    let fixture = Fixture::new();
    let (summary, _) = fixture.verify().unwrap();
    let thin = summary["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|asset| asset["verified"]["target"] == "aarch64-apple-darwin")
        .unwrap();
    assert_eq!(thin["verified"]["runtime"]["class"], "virtual-machine");

    let universal = |fixture: &Fixture, triple: &str| {
        fixture
            .evidence
            .join(UNIVERSAL)
            .join(format!("{triple}.json"))
    };
    for triple in ["aarch64-apple-darwin", "x86_64-apple-darwin"] {
        let fixture = Fixture::new();
        fixture.edit_json(&universal(&fixture, triple), |record| {
            record["class"] = json!("emulated");
        });
        let error = fixture.error();
        assert!(
            error.contains(&format!(
                "universal evidence for {triple} ran emulated, weaker than the selected virtual-machine class"
            )),
            "{error}"
        );
        let fixture = Fixture::new();
        fixture.edit_json(&universal(&fixture, triple), |record| {
            record["class"] = json!("native");
        });
        fixture.edit_json(&fixture.evidence.join(format!("{triple}.json")), |report| {
            report["runtime"]["environment"]["class"] = json!("native");
        });
        fixture.verify().unwrap();
        let fixture = Fixture::new();
        fixture.edit_json(&universal(&fixture, triple), |record| {
            record["class"] = json!("bare-metal");
        });
        assert!(fixture.error().contains("is invalid"));
    }
}

#[test]
fn an_emulated_linux_arm64_minimum_needs_a_hardware_replay_of_its_archive() {
    let triple = "aarch64-unknown-linux-gnu";
    let fixture = Fixture::new();
    let (summary, _) = fixture.verify().unwrap();
    let asset = summary["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|asset| asset["verified"]["target"] == triple)
        .unwrap();
    assert_eq!(asset["verified"]["runtime"]["class"], "emulated");
    assert_eq!(
        asset["verified"]["hardware_replay"],
        json!({
            "runner": "ubuntu-22.04-arm",
            "class": "virtual-machine",
            "versions": {"os": "22.04", "kernel": "6.8.0", "glibc": "2.35"},
        })
    );
    // No other target needs one.
    assert_eq!(
        summary["assets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|asset| asset["verified"].get("hardware_replay").is_some())
            .count(),
        1
    );

    let replay = |fixture: &Fixture| {
        fixture
            .evidence
            .join(HARDWARE_REPLAY)
            .join(format!("{triple}.json"))
    };
    type Edit = fn(&mut Value);
    let cases: [(Edit, &str); 10] = [
        (
            |record| record["class"] = json!("emulated"),
            "has no passing run on ubuntu-22.04-arm as virtual-machine or stronger",
        ),
        (
            |record| record["passed"] = json!(false),
            "has no passing run",
        ),
        (
            |record| record["runner"] = json!("ubuntu-24.04-arm"),
            "has no passing run",
        ),
        (
            |record| record["versions"]["glibc"] = json!("2.39"),
            "ran glibc \"2.39\", not the selected 2.35",
        ),
        (
            |record| record["versions"]["os"] = json!("24.04"),
            "ran os \"24.04\", not the selected 22.04",
        ),
        (
            |record| record["archive_sha256"] = json!("e".repeat(64)),
            "describes another archive",
        ),
        (
            |record| record["sha256"] = json!("e".repeat(64)),
            "describes another archive",
        ),
        (
            |record| record["source_commit"] = json!(OTHER_COMMIT),
            "is stale",
        ),
        (
            |record| record["checks"] = json!(["startup"]),
            "omits the version check",
        ),
        (
            |record| {
                record["checks"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|check| check != "host-inspection")
            },
            "omits the host-inspection check",
        ),
    ];
    for (edit, expected) in cases {
        let fixture = Fixture::new();
        fixture.edit_json(&replay(&fixture), edit);
        let error = fixture
            .verify()
            .err()
            .unwrap_or_else(|| panic!("the gate accepted a replay that should fail: {expected}"))
            .to_string();
        assert!(
            error.contains(&format!("hardware replay of {triple} {expected}")),
            "{error}"
        );
    }

    let fixture = Fixture::new();
    fs::remove_file(replay(&fixture)).unwrap();
    assert!(
        fixture
            .error()
            .contains("release evidence lacks hardware-replay/aarch64-unknown-linux-gnu.json")
    );
}
