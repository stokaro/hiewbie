//! Release-wide verification of one candidate asset directory.
//!
//! The gate requires exactly the assets the target manifest names plus a
//! `SHA256SUMS` list, matches each asset with its digest, and checks every
//! package against its recorded identity and minimum-runtime evidence. Native
//! packages are then rebuilt from their executable and evidence by the
//! deterministic packager, universal macOS slices are matched with the tested
//! inputs, and the browser archive with its browser qualification reports.
//! Like `validate-evidence`, it trusts producer logs; it is not an attestation.

mod archive;
mod windows;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::Command;

use hiewbie_core::patch::hex;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Result;
use crate::evidence::{self, EvidenceState, tests_selected_minimum};
use crate::inspection::{ArtifactIdentity, hex_identifier, open_artifact};
use crate::manifest::{
    HardwareReplay, Manifest, RuntimeClass, SupplementalArtifact, System, Target, version,
};

pub const CHECKSUMS: &str = "SHA256SUMS";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_ASSET: u64 = 256 * 1024 * 1024;
const MAX_CHECKSUMS: u64 = 64 * 1024;
const MAX_RECORD: u64 = 4 * 1024 * 1024;
const UNIVERSAL: &str = "universal-apple-darwin";
const HARDWARE_REPLAY: &str = "hardware-replay";
const UNIVERSAL_KIND: &str = "macos-universal-signing-candidate";
const BROWSER_CHANNEL: &str = "release-candidate";
const CURRENT_BROWSER: &str = "browser-current.json";
const MINIMUM_BROWSER: &str = "browser-minimum.json";

pub struct Request<'a> {
    pub commit: &'a str,
    pub assets: &'a Path,
    pub evidence: &'a Path,
}

/// One native package whose records agree, handed to the deep check.
pub struct NativePackage<'a> {
    pub target: &'a Target,
    pub archive: &'a Path,
    pub executable: &'a [u8],
    /// The helper the target's manifest row names, as the archive holds it.
    pub helper: Option<&'a [u8]>,
    pub evidence: &'a Path,
}

enum Asset<'a> {
    Native(&'a Target),
    Browser(&'a Target),
    Universal(&'a SupplementalArtifact),
}

/// Verify a candidate from this exact checkout and print nothing; the caller
/// reports the returned summary.
pub fn run(root: &Path, manifest: &Manifest, request: &Request<'_>) -> Result<Value> {
    require_checkout(root, request.commit)?;
    verify(manifest, request, &mut |package: NativePackage<'_>| {
        let directory = tempfile::tempdir()?;
        let name = if package.target.runtime.system == System::Windows {
            "hiewbie.exe"
        } else {
            "hiewbie"
        };
        let artifact = directory.path().join(name);
        fs::write(&artifact, package.executable)?;
        let helper = match (package.helper, package.target.build.helpers.first()) {
            (Some(bytes), Some(helper)) => {
                let path = directory.path().join(&helper.file);
                fs::write(&path, bytes)?;
                Some(path)
            }
            _ => None,
        };
        crate::package::run(
            root,
            manifest,
            crate::package::Request {
                target: &package.target.triple,
                artifact: &artifact,
                commit: request.commit,
                evidence: package.evidence,
                archive: package.archive,
                helper: helper.as_deref(),
                verify: true,
            },
        )?;
        Ok(())
    })
}

/// Packages are rebuilt from the checkout's notices, license and lockfile, so
/// the checkout must be the candidate commit without tracked changes.
fn require_checkout(root: &Path, commit: &str) -> Result<()> {
    let git = |args: &[&str]| -> Result<String> {
        let output = Command::new("git").current_dir(root).args(args).output()?;
        if !output.status.success() {
            return Err(format!("git {} failed", args.join(" ")).into());
        }
        Ok(String::from_utf8(output.stdout)?)
    };
    if git(&["rev-parse", "HEAD"])?.trim() != commit {
        return Err(format!("verify-release must run from a checkout of {commit}").into());
    }
    if !git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        return Err("verify-release needs a checkout without tracked changes".into());
    }
    Ok(())
}

pub fn verify(
    manifest: &Manifest,
    request: &Request<'_>,
    native: &mut dyn FnMut(NativePackage<'_>) -> Result<()>,
) -> Result<Value> {
    if !hex_identifier(request.commit, 40) {
        return Err("--commit requires a full lowercase Git SHA".into());
    }
    let expected = expected_assets(manifest)?;
    check_inventory(request.assets, &expected)?;
    let listed = read_checksums(request.assets, &expected)?;
    let mut identities = BTreeMap::new();
    let mut reports = Vec::new();
    // Universal inputs refer to the native packages, so verify those first.
    let mut ordered: Vec<_> = expected.iter().collect();
    ordered.sort_by_key(|(_, asset)| matches!(asset, Asset::Universal(_)));
    for (name, asset) in ordered {
        let path = request.assets.join(name);
        let bytes = read_bounded(&path, MAX_ASSET)?;
        let digest = sha256(&bytes);
        if listed.get(name) != Some(&digest) {
            return Err(format!("{CHECKSUMS} digest for {name} does not match the asset").into());
        }
        let candidate = Candidate {
            name,
            path: &path,
            bytes: &bytes,
            digest: &digest,
        };
        let detail = match asset {
            Asset::Native(target) => {
                let (identity, detail) = verify_native(target, &candidate, request, native)?;
                identities.insert(target.triple.clone(), identity);
                detail
            }
            Asset::Browser(target) => verify_browser(target, &candidate, request)?,
            Asset::Universal(supplement) => {
                verify_universal(manifest, supplement, &candidate, request, &identities)?
            }
        };
        reports.push(json!({
            "name": name,
            "sha256": digest,
            "size": bytes.len(),
            "verified": detail,
        }));
    }
    Ok(json!({
        "commit": request.commit,
        "version": VERSION,
        "assets": reports,
        "scope": "Every required asset, its checksum, package records and minimum-runtime evidence agree for this commit. Producer evidence is trusted, not attested.",
    }))
}

struct Candidate<'a> {
    name: &'a str,
    path: &'a Path,
    bytes: &'a [u8],
    digest: &'a str,
}

fn expected_assets(manifest: &Manifest) -> Result<BTreeMap<String, Asset<'_>>> {
    let mut assets = BTreeMap::new();
    let mut add = |template: &str, asset| {
        let name = template.replace("{version}", VERSION);
        if assets.insert(name.clone(), asset).is_some() {
            return Err(format!("the manifest names asset {name} twice"));
        }
        Ok(())
    };
    for target in manifest.targets.iter().filter(|target| target.required) {
        if target.runtime.system == System::Browser {
            add(&target.artifact_template, Asset::Browser(target))?;
        } else {
            add(&target.artifact_template, Asset::Native(target))?;
        }
    }
    for supplement in manifest
        .supplemental_artifacts
        .iter()
        .filter(|supplement| supplement.required)
    {
        add(&supplement.artifact_template, Asset::Universal(supplement))?;
    }
    Ok(assets)
}

fn check_inventory(directory: &Path, expected: &BTreeMap<String, Asset<'_>>) -> Result<()> {
    let mut present = BTreeSet::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "release asset names must be UTF-8")?;
        if !entry.file_type()?.is_file() {
            return Err(format!("release asset {name} is not a regular file").into());
        }
        present.insert(name);
    }
    let wanted: BTreeSet<String> = expected
        .keys()
        .cloned()
        .chain([CHECKSUMS.to_owned()])
        .collect();
    let missing: Vec<_> = wanted.difference(&present).map(String::as_str).collect();
    if !missing.is_empty() {
        return Err(format!(
            "release candidate lacks required assets: {}",
            missing.join(", ")
        )
        .into());
    }
    let extra: Vec<_> = present.difference(&wanted).map(String::as_str).collect();
    if !extra.is_empty() {
        return Err(format!(
            "release candidate has unexpected assets: {}",
            extra.join(", ")
        )
        .into());
    }
    Ok(())
}

fn read_checksums(
    directory: &Path,
    expected: &BTreeMap<String, Asset<'_>>,
) -> Result<BTreeMap<String, String>> {
    let text = String::from_utf8(read_bounded(&directory.join(CHECKSUMS), MAX_CHECKSUMS)?)
        .map_err(|_| format!("{CHECKSUMS} is not UTF-8"))?;
    let mut listed = BTreeMap::new();
    for line in text.lines() {
        let (digest, name) = line
            .split_once("  ")
            .filter(|(digest, name)| hex_identifier(digest, 64) && !name.is_empty())
            .ok_or_else(|| format!("malformed {CHECKSUMS} line {line:?}"))?;
        if listed.insert(name.to_owned(), digest.to_owned()).is_some() {
            return Err(format!("{CHECKSUMS} lists {name} twice").into());
        }
    }
    if !listed.keys().eq(expected.keys()) {
        return Err(format!("{CHECKSUMS} must list exactly the release assets").into());
    }
    Ok(listed)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeRecord {
    schema_version: u32,
    version: String,
    identity: ArtifactIdentity,
    baseline_id: String,
    #[serde(rename = "build_inputs")]
    _build_inputs: BTreeMap<String, String>,
    files: BTreeMap<String, FileRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRecord {
    size: u64,
    sha256: String,
    mode: Option<u32>,
}

struct NativeDigests {
    executable: String,
    helper: Option<String>,
}

fn verify_native(
    target: &Target,
    candidate: &Candidate<'_>,
    request: &Request<'_>,
    native: &mut dyn FnMut(NativePackage<'_>) -> Result<()>,
) -> Result<(NativeDigests, Value)> {
    let name = candidate.name;
    let (files, record) = if target.artifact_template.ends_with(".zip") {
        let stem = name.strip_suffix(".zip").ok_or("invalid ZIP asset name")?;
        package_files(archive::read_zip(candidate.bytes)?, stem, name)?
    } else {
        let stem = name
            .strip_suffix(".tar.gz")
            .ok_or("invalid tar.gz asset name")?;
        package_files(archive::read_tar_gz(candidate.bytes)?, stem, name)?
    };
    let record: NativeRecord = serde_json::from_slice(&record)
        .map_err(|error| format!("package {name} has an invalid package.json: {error}"))?;
    if record.schema_version != 1 || record.version != VERSION {
        return Err(format!(
            "package {name} was built as version {}, expected {VERSION}",
            record.version
        )
        .into());
    }
    check_recorded_files(name, &files, &record.files, true)?;
    let executable_name = if target.runtime.system == System::Windows {
        "hiewbie.exe"
    } else {
        "hiewbie"
    };
    let executable = &files
        .get(executable_name)
        .ok_or_else(|| format!("package {name} lacks {executable_name}"))?
        .bytes;
    let helper = match target.build.helpers.first() {
        Some(helper) => Some(
            files
                .get(&helper.file)
                .ok_or_else(|| format!("package {name} lacks {}", helper.file))?
                .bytes
                .as_slice(),
        ),
        None => None,
    };
    let identity = ArtifactIdentity {
        target: target.triple.clone(),
        source_commit: request.commit.to_owned(),
        sha256: sha256(executable),
        size: executable.len() as u64,
    };
    if record.identity.target != target.triple {
        return Err(format!(
            "package {name} holds an executable for {}, expected {}",
            record.identity.target, target.triple
        )
        .into());
    }
    if record.identity.source_commit != request.commit {
        return Err(format!(
            "package {name} was built from {}, expected {}",
            record.identity.source_commit, request.commit
        )
        .into());
    }
    if record.identity != identity || record.baseline_id != target.runtime.id {
        return Err(
            format!("package {name} records a different executable or runtime baseline").into(),
        );
    }
    let evidence_path = request.evidence.join(format!("{}.json", target.triple));
    if !evidence_path.is_file() {
        return Err(format!("release evidence lacks {}.json", target.triple).into());
    }
    let report = evidence::load(&evidence_path)?;
    if report.identity.source_commit != request.commit {
        return Err(format!(
            "evidence for {} is stale: it names commit {}",
            target.triple, report.identity.source_commit
        )
        .into());
    }
    if report.identity != identity {
        return Err(format!(
            "evidence for {} describes a different executable",
            target.triple
        )
        .into());
    }
    let runtime = report
        .runtime
        .as_ref()
        .filter(|runtime| {
            report.state == EvidenceState::RuntimeVerified
                && runtime.minimum_runtime_tested
                && runtime.passed
        })
        .ok_or_else(|| {
            format!(
                "evidence for {} has no passing minimum-runtime result",
                target.triple
            )
        })?;
    let minimum_class = target.runtime.minimum_class;
    if !runtime.environment.class.satisfies(minimum_class) {
        return Err(format!(
            "evidence for {} ran {}, weaker than the selected {} class",
            target.triple,
            runtime.environment.class.name(),
            minimum_class.name()
        )
        .into());
    }
    let replay = target
        .runtime
        .hardware_replay
        .as_ref()
        .map(|replay| verify_hardware_replay(target, replay, candidate, request, &identity))
        .transpose()?;
    native(NativePackage {
        target,
        archive: candidate.path,
        executable,
        helper,
        evidence: &evidence_path,
    })?;
    let mut detail = json!({
        "kind": "native",
        "target": target.triple,
        "executable_sha256": identity.sha256,
        "runtime": {
            "class": runtime.environment.class,
            "versions": runtime.environment.versions,
            "minimum_runtime_tested": true,
        },
    });
    if let Some(replay) = replay {
        detail["hardware_replay"] = replay;
    }
    if target.runtime.system == System::Windows {
        detail["windows_archive"] = windows::verify(
            target,
            candidate,
            request,
            &identity,
            helper.ok_or("Windows package lacks its HEM helper")?,
        )?;
    }
    let digests = NativeDigests {
        executable: identity.sha256,
        helper: helper.map(sha256),
    };
    Ok((digests, detail))
}

/// `hardware-replay.json` from `build/linux/hardware_replay.py`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HardwareReplayRecord {
    source_commit: String,
    target: String,
    runner: String,
    class: RuntimeClass,
    versions: BTreeMap<String, String>,
    sha256: String,
    archive_sha256: String,
    checks: Vec<String>,
    description: String,
    passed: bool,
}

/// The packaged archive must also have passed on real CPU hardware when its
/// minimum-runtime record is emulated.
fn verify_hardware_replay(
    target: &Target,
    replay: &HardwareReplay,
    candidate: &Candidate<'_>,
    request: &Request<'_>,
    identity: &ArtifactIdentity,
) -> Result<Value> {
    let triple = &target.triple;
    let relative = format!("{HARDWARE_REPLAY}/{triple}.json");
    let path = request.evidence.join(&relative);
    if !path.is_file() {
        return Err(format!("release evidence lacks {relative}").into());
    }
    let record: HardwareReplayRecord = serde_json::from_slice(&read_bounded(&path, MAX_RECORD)?)
        .map_err(|error| format!("{relative} is invalid: {error}"))?;
    if record.source_commit != request.commit {
        return Err(format!(
            "hardware replay of {triple} is stale: it names commit {}",
            record.source_commit
        )
        .into());
    }
    if record.target != *triple
        || record.sha256 != identity.sha256
        || record.archive_sha256 != candidate.digest
    {
        return Err(format!("hardware replay of {triple} describes another archive").into());
    }
    if !record.passed
        || record.runner != replay.runner
        || record.description.trim().is_empty()
        || !record.class.satisfies(replay.minimum_class)
    {
        return Err(format!(
            "hardware replay of {triple} has no passing run on {} as {} or stronger",
            replay.runner,
            replay.minimum_class.name()
        )
        .into());
    }
    for component in &replay.versions {
        let selected = target
            .runtime
            .minimum_versions
            .get(component)
            .ok_or_else(|| format!("{triple} selects no minimum {component}"))?;
        let actual = record.versions.get(component).map_or("", String::as_str);
        if !tests_selected_minimum(target.runtime.system, component, actual, selected) {
            return Err(format!(
                "hardware replay of {triple} ran {component} {actual:?}, not the selected {selected}"
            )
            .into());
        }
    }
    if let Some(check) = target
        .runtime
        .runtime_checks
        .iter()
        .find(|check| !record.checks.contains(check))
    {
        return Err(format!("hardware replay of {triple} omits the {check} check").into());
    }
    Ok(json!({
        "runner": record.runner,
        "class": record.class,
        "versions": record.versions,
    }))
}

/// Strip the archive's top directory and split off its package.json.
fn package_files(
    entries: archive::Entries,
    stem: &str,
    name: &str,
) -> Result<(archive::Entries, Vec<u8>)> {
    let prefix = format!("{stem}/");
    let mut files = archive::Entries::new();
    for (path, entry) in entries {
        let relative = path
            .strip_prefix(&prefix)
            .ok_or_else(|| format!("package {name} has {path} outside {stem}/"))?;
        files.insert(relative.to_owned(), entry);
    }
    let record = files
        .get("package.json")
        .filter(|entry| entry.mode == 0o644)
        .ok_or_else(|| format!("package {name} lacks package.json"))?
        .bytes
        .clone();
    Ok((files, record))
}

fn check_recorded_files(
    name: &str,
    files: &archive::Entries,
    recorded: &BTreeMap<String, FileRecord>,
    modes_recorded: bool,
) -> Result<()> {
    for (path, record) in recorded {
        let entry = files
            .get(path)
            .ok_or_else(|| format!("package {name} lacks recorded file {path}"))?;
        let mode = crate::package::mode(path);
        if entry.bytes.len() as u64 != record.size
            || sha256(&entry.bytes) != record.sha256
            || entry.mode != mode
            || record.mode.is_some_and(|recorded| recorded != mode)
            || (modes_recorded && record.mode.is_none())
        {
            return Err(format!("package {name} file {path} differs from package.json").into());
        }
    }
    if let Some(path) = files
        .keys()
        .find(|path| *path != "package.json" && !recorded.contains_key(*path))
    {
        return Err(format!("package {name} contains unrecorded file {path}").into());
    }
    Ok(())
}

#[derive(Deserialize)]
struct UniversalRecord {
    schema_version: u32,
    kind: String,
    source: UniversalSource,
    files: BTreeMap<String, FileRecord>,
}

#[derive(Deserialize)]
struct UniversalSource {
    commit: String,
    version: String,
    target: String,
    artifact: String,
    inputs: Vec<UniversalInput>,
}

#[derive(Deserialize)]
struct UniversalInput {
    target: String,
    source_commit: String,
    sha256: String,
    slice_sha256: String,
    slice_inspection: String,
    helper_sha256: String,
    helper_slice_sha256: String,
    helper_slice_inspection: String,
}

impl UniversalInput {
    fn check_programs(
        &self,
        native: &NativeDigests,
        editor_slice: &str,
        helper_slice: &str,
    ) -> Result<()> {
        let triple = &self.target;
        if native.executable != self.sha256 {
            return Err(format!(
                "universal input {triple} is not the packaged {triple} executable"
            )
            .into());
        }
        if self.slice_sha256 != editor_slice {
            return Err(format!(
                "universal {triple} slice differs from the slice matched with its tested input"
            )
            .into());
        }
        if self.slice_inspection != "complete" {
            return Err(format!("incomplete {triple} editor slice inspection").into());
        }
        if native.helper.as_deref() != Some(&self.helper_sha256) {
            return Err(
                format!("universal input {triple} is not the packaged {triple} helper").into(),
            );
        }
        if self.helper_slice_sha256 != helper_slice {
            return Err(
                format!("universal {triple} helper slice differs from its signed record").into(),
            );
        }
        if self.helper_slice_inspection != "complete" {
            return Err(format!("incomplete {triple} helper slice inspection").into());
        }
        Ok(())
    }
}

/// `runtime.json` from a universal replay by `build/macos/candidate.py`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UniversalRuntime {
    source_commit: String,
    target: String,
    class: RuntimeClass,
    macos_version: String,
    sha256: String,
    helper_sha256: String,
    archive_sha256: String,
    help_version_capabilities_pty: String,
    host_inspection: String,
    minimum_runtime_tested: bool,
}

/// Read the CPU tags in each program independently. The editor and helper
/// may store the two slices in different orders.
fn signed_slices<'t>(
    name: &str,
    executable: &[u8],
    input_targets: &[&'t Target],
) -> Result<BTreeMap<&'t str, String>> {
    let mut slices = BTreeMap::new();
    for (cpu, slice) in archive::fat_slices(executable)? {
        let target = input_targets
            .iter()
            .find(|target| macho_cpu(&target.runtime.machine) == Some(cpu))
            .ok_or_else(|| format!("{name} has a slice for CPU type {cpu:#x}"))?;
        if slices
            .insert(target.triple.as_str(), sha256(slice))
            .is_some()
        {
            return Err(format!("{name} repeats the {} slice", target.triple).into());
        }
    }
    Ok(slices)
}

fn verify_universal(
    manifest: &Manifest,
    supplement: &SupplementalArtifact,
    candidate: &Candidate<'_>,
    request: &Request<'_>,
    identities: &BTreeMap<String, NativeDigests>,
) -> Result<Value> {
    let name = candidate.name;
    let stem = name
        .strip_suffix(".tar.gz")
        .ok_or("universal asset must be a tar.gz archive")?;
    let (files, record) = package_files(archive::read_tar_gz(candidate.bytes)?, stem, name)?;
    let record: UniversalRecord = serde_json::from_slice(&record)
        .map_err(|error| format!("package {name} has an invalid package.json: {error}"))?;
    if record.schema_version != 1 || record.kind != UNIVERSAL_KIND {
        return Err(format!("package {name} is not a universal macOS candidate").into());
    }
    check_recorded_files(name, &files, &record.files, false)?;
    let source = &record.source;
    if source.commit != request.commit {
        return Err(format!(
            "package {name} was built from {}, expected {}",
            source.commit, request.commit
        )
        .into());
    }
    if source.version != VERSION || source.target != UNIVERSAL || source.artifact != name {
        return Err(format!("package {name} records another version or artifact").into());
    }
    let executable = &files
        .get("hiewbie")
        .ok_or_else(|| format!("package {name} lacks hiewbie"))?
        .bytes;
    let executable_digest = sha256(executable);
    let mut inputs = BTreeMap::new();
    for input in &source.inputs {
        if inputs.insert(input.target.as_str(), input).is_some() {
            return Err(format!("package {name} lists input {} twice", input.target).into());
        }
    }
    let combined: BTreeSet<&str> = supplement.inputs.iter().map(String::as_str).collect();
    if combined.len() != supplement.inputs.len() || !inputs.keys().copied().eq(combined) {
        return Err(format!(
            "package {name} must combine exactly {}",
            supplement.inputs.join(" and ")
        )
        .into());
    }
    let input_targets = supplement
        .inputs
        .iter()
        .map(|triple| manifest.target(triple))
        .collect::<Result<Vec<_>>>()?;
    let slices = signed_slices("universal editor", executable, &input_targets)?;
    let helper_file = input_targets
        .first()
        .and_then(|target| target.build.helpers.first())
        .ok_or("universal input names no HEM helper")?
        .file
        .as_str();
    if input_targets.iter().any(
        |target| !matches!(target.build.helpers.as_slice(), [helper] if helper.file == helper_file),
    ) {
        return Err("universal inputs must name the same HEM helper".into());
    }
    let helper = &files
        .get(helper_file)
        .ok_or_else(|| format!("package {name} lacks {helper_file}"))?
        .bytes;
    let helper_digest = sha256(helper);
    let helper_slices = signed_slices("universal helper", helper, &input_targets)?;
    let mut runtimes = Vec::new();
    for target in &input_targets {
        let triple = &target.triple;
        let input = inputs[triple.as_str()];
        if input.source_commit != request.commit {
            return Err(format!("universal input {triple} was built from another commit").into());
        }
        let native = identities
            .get(triple)
            .ok_or_else(|| format!("missing native package for universal input {triple}"))?;
        let slice = slices
            .get(triple.as_str())
            .ok_or_else(|| format!("package {name} lacks the {triple} slice"))?;
        let helper_slice = helper_slices
            .get(triple.as_str())
            .ok_or_else(|| format!("package {name} lacks the {triple} helper slice"))?;
        input.check_programs(native, slice, helper_slice)?;
        let path = request
            .evidence
            .join(UNIVERSAL)
            .join(format!("{triple}.json"));
        if !path.is_file() {
            return Err(format!("release evidence lacks {UNIVERSAL}/{triple}.json").into());
        }
        let runtime: UniversalRuntime =
            serde_json::from_slice(&read_bounded(&path, MAX_RECORD)?)
                .map_err(|error| format!("{UNIVERSAL}/{triple}.json is invalid: {error}"))?;
        if runtime.source_commit != request.commit {
            return Err(format!(
                "universal evidence for {triple} is stale: it names commit {}",
                runtime.source_commit
            )
            .into());
        }
        if !runtime.class.satisfies(target.runtime.minimum_class) {
            return Err(format!(
                "universal evidence for {triple} ran {}, weaker than the selected {} class",
                runtime.class.name(),
                target.runtime.minimum_class.name()
            )
            .into());
        }
        if runtime.target != *triple
            || runtime.sha256 != executable_digest
            || runtime.archive_sha256 != candidate.digest
        {
            return Err(
                format!("universal evidence for {triple} describes another archive").into(),
            );
        }
        if runtime.helper_sha256 != helper_digest {
            return Err(
                format!("universal evidence for {triple} replayed another HEM helper").into(),
            );
        }
        let floor = target
            .runtime
            .minimum_versions
            .get("os")
            .ok_or("macOS targets select a minimum OS version")?;
        if !runtime.minimum_runtime_tested
            || runtime.help_version_capabilities_pty != "passed"
            || runtime.host_inspection != "passed"
            || !tests_selected_minimum(System::Macos, "os", &runtime.macos_version, floor)
        {
            return Err(format!(
                "universal evidence for {triple} has no passing run on macOS {floor}"
            )
            .into());
        }
        runtimes.push(json!({"target": triple, "macos_version": runtime.macos_version}));
    }
    Ok(json!({
        "kind": "universal",
        "inputs": supplement.inputs,
        "executable_sha256": executable_digest,
        "minimum_runtimes": runtimes,
    }))
}

/// Mach-O CPU types for the manifest's macOS machines.
fn macho_cpu(machine: &str) -> Option<u32> {
    match machine {
        "aarch64" => Some(0x0100_000C),
        "x86_64" => Some(0x0100_0007),
        _ => None,
    }
}

#[derive(Deserialize)]
struct BrowserBuild {
    commit: String,
    channel: String,
}

#[derive(Deserialize)]
struct NoticeInventory {
    application: String,
    target: String,
    registry_packages: Vec<NoticePackage>,
}

#[derive(Deserialize)]
struct NoticePackage {
    package: String,
    version: String,
    notices: Vec<String>,
}

/// A report written by `scripts/qualify_browser_archive.py`.
#[derive(Deserialize)]
struct BrowserReport {
    schema: u32,
    artifact: BrowserArtifact,
    fixture: BrowserFixture,
    browser: Option<BrowserIdentity>,
    result: BrowserResult,
}

#[derive(Deserialize)]
struct BrowserArtifact {
    sha256: String,
    size: u64,
    build: BrowserBuild,
}

#[derive(Deserialize)]
struct BrowserFixture {
    required_checks: Vec<String>,
}

#[derive(Deserialize)]
struct BrowserIdentity {
    family: String,
    version: String,
}

#[derive(Deserialize)]
struct BrowserResult {
    status: String,
    exit_code: Option<i64>,
    checks: BTreeMap<String, bool>,
}

fn verify_browser(
    target: &Target,
    candidate: &Candidate<'_>,
    request: &Request<'_>,
) -> Result<Value> {
    let name = candidate.name;
    let files = archive::read_zip(candidate.bytes)?;
    let member = |path: &str| -> Result<&[u8]> {
        files
            .get(path)
            .map(|entry| entry.bytes.as_slice())
            .filter(|bytes| !bytes.is_empty())
            .ok_or_else(|| format!("browser archive {name} lacks {path}").into())
    };
    if !member("hiewbie_web.wasm")?.starts_with(b"\0asm\x01\0\0\0") {
        return Err(format!("browser archive {name} has no WebAssembly module").into());
    }
    let build: BrowserBuild =
        serde_json::from_slice(member("build-info.json")?).map_err(|error| {
            format!("browser archive {name} has an invalid build-info.json: {error}")
        })?;
    if build.commit != request.commit {
        return Err(format!(
            "browser archive {name} was built from {}, expected {}",
            build.commit, request.commit
        )
        .into());
    }
    if build.channel != BROWSER_CHANNEL {
        return Err(format!(
            "browser archive {name} is a {} build, not a {BROWSER_CHANNEL}",
            build.channel
        )
        .into());
    }
    for path in [
        "LICENSE",
        "THIRD_PARTY_NOTICES.md",
        "notices/dependencies.txt",
    ] {
        member(path)?;
    }
    let inventory: NoticeInventory = serde_json::from_slice(member("notices/inventory.json")?)
        .map_err(|error| format!("browser notice inventory is invalid: {error}"))?;
    if inventory.application != "hiewbie-web" || inventory.target != target.triple {
        return Err("browser notice inventory describes another graph".into());
    }
    for package in &inventory.registry_packages {
        if package.notices.is_empty() {
            return Err(format!(
                "browser archive retains no notice for {} {}",
                package.package, package.version
            )
            .into());
        }
        for notice in &package.notices {
            member(notice)?;
        }
    }
    let minimum = target
        .runtime
        .minimum_versions
        .get("chrome")
        .ok_or("the browser target selects a minimum Chrome version")?;
    let mut tested = Vec::new();
    for file in [CURRENT_BROWSER, MINIMUM_BROWSER] {
        let path = request.evidence.join(file);
        if !path.is_file() {
            return Err(format!("release evidence lacks {file}").into());
        }
        let report: BrowserReport = serde_json::from_slice(&read_bounded(&path, MAX_RECORD)?)
            .map_err(|error| format!("{file} is invalid: {error}"))?;
        if report.schema != 1 || report.artifact.build.commit != request.commit {
            return Err(format!(
                "{file} is stale: it names commit {}",
                report.artifact.build.commit
            )
            .into());
        }
        if report.artifact.sha256 != candidate.digest
            || report.artifact.size != candidate.bytes.len() as u64
        {
            return Err(format!("{file} qualified another browser archive").into());
        }
        let browser = report
            .browser
            .as_ref()
            .filter(|_| {
                report.result.status == "passed"
                    && report.result.exit_code == Some(0)
                    && [crate::manifest::HOST_INSPECTION, "shared-p0"]
                        .iter()
                        .all(|required| {
                            report
                                .fixture
                                .required_checks
                                .iter()
                                .any(|name| name == required)
                        })
                    && report
                        .fixture
                        .required_checks
                        .iter()
                        .all(|check| report.result.checks.get(check) == Some(&true))
            })
            .ok_or_else(|| format!("{file} has no passing browser replay"))?;
        let (Some(actual), Some(floor)) = (version(&browser.version), version(minimum)) else {
            return Err(format!("{file} reports an invalid browser version").into());
        };
        if (file == MINIMUM_BROWSER && browser.version != *minimum) || actual < floor {
            return Err(format!(
                "{file} tested {} {}, not the selected minimum {minimum}",
                browser.family, browser.version
            )
            .into());
        }
        tested.push(json!({"family": browser.family, "version": browser.version}));
    }
    Ok(json!({
        "kind": "browser",
        "target": target.triple,
        "notice_packages": inventory.registry_packages.len(),
        "browsers": tested,
    }))
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_artifact(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} exceeds {limit} bytes", path.display()).into());
    }
    Ok(bytes)
}

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests;
