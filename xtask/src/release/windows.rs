//! Minimum-host replay of the actual Windows ZIP after evidence promotion.

use super::{
    ArtifactIdentity, Candidate, MAX_RECORD, Request, Result, Target, VERSION, read_bounded, sha256,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replay {
    source_commit: String,
    target: String,
    archive_sha256: String,
    sha256: String,
    helper_sha256: String,
    version: String,
    os_build: u32,
    machine: String,
    scenario_profile: String,
    scenarios: Vec<String>,
    host_inspection: String,
    helper_edit: String,
    passed: bool,
}

// Both archive profiles run the common prompt suite. Only the newer console
// passes the VT input sequences through to the editor. New cases may be added
// without invalidating the required set.
pub(super) const COMMON: &str = "
    default-text.bin nes-cartridge.nes nes-read-only.nes nes-assets.nes nes-uxrom.nes nes-cnrom.nes
    workflow.bin files-history-unicode-path fs-main.bin settings-on.bin settings-off.bin
    fill-paste.bin hist-alt.bin block-edit.bin decode-copy.bin noop-move.bin native-mouse.bin
    search-help.bin find-recall.bin asm-x86.bin asm-hist.bin wb-hist.bin put-pick.bin oem-blk.bin
    asm-mem.bin asm-rip.bin asm-nop.bin asm-arm.bin asm-drop.bin asm-ro.bin asm-mask.bin asm-search.bin
    asm-near.bin opcode.bin catalog.bin display-base.bin hex-high.bin code-low.bin code-tab.bin
    macro-help.bin decoder-base.bin text-insert.txt code-page.txt filter.bin manifest.bin
    integer-bits.bin integer.bin base-footer.bin strings-store.bin screen.bin";
pub(super) const VT: &str = "
    vt-paste.bin vt-help-paste.bin vt-edit-paste.bin vt-key-report-redaction
    vt-raw-base.bin vt-crypt.bin";

// The P0 launches follow the regular minimum profile. Separate launches check
// read-only refusal, saving and reopening, and reopening after a discard.
fn complete_scenarios(names: &[String], extra: &str) -> bool {
    const P0: &[(&str, usize)] = &[
        ("one.bin", 3),
        ("restore.bin", 2),
        ("discard.bin", 2),
        ("history.bin", 2),
        ("modes.bin", 1),
        ("reverse.bin", 2),
        ("all.bin", 2),
        ("section.bin", 1),
        ("pe32.bin", 2),
        ("pe64.bin", 2),
        ("find.bin", 1),
        ("cp866.bin", 1),
    ];
    let count = P0.iter().map(|(_, n)| n).sum::<usize>();
    let Some(start) = names.len().checked_sub(count) else {
        return false;
    };
    let (regular, shared) = names.split_at(start);
    COMMON
        .split_ascii_whitespace()
        .chain(extra.split_ascii_whitespace())
        .all(|required| regular.iter().any(|s| s == required))
        && P0
            .iter()
            .all(|&(name, n)| shared.iter().filter(|s| *s == name).count() == n)
}

pub(super) fn verify(
    target: &Target,
    candidate: &Candidate<'_>,
    request: &Request<'_>,
    identity: &ArtifactIdentity,
    helper: &[u8],
) -> Result<Value> {
    let relative = format!("windows-archive/{}.json", target.triple);
    let path = request.evidence.join(&relative);
    let bytes = read_bounded(&path, MAX_RECORD)
        .map_err(|error| format!("cannot read {relative}: {error}"))?;
    let run: Replay = serde_json::from_slice(&bytes)
        .map_err(|error| format!("{relative} is invalid: {error}"))?;
    if run.source_commit != request.commit
        || run.target != target.triple
        || run.version != VERSION
        || run.archive_sha256 != candidate.digest
        || run.sha256 != identity.sha256
        || run.helper_sha256 != sha256(helper)
    {
        return Err(format!("{relative} does not match the extracted package").into());
    }
    let (profile, extra) = match target.runtime.machine.as_str() {
        "x86_64" => ("Windows1809Minimum", ""),
        "aarch64" => ("Full", VT),
        machine => return Err(format!("no Windows replay profile for {machine}").into()),
    };
    if !run.passed
        || run.machine != target.runtime.machine
        || target.runtime.minimum_versions.get("build") != Some(&run.os_build.to_string())
        || run.scenario_profile != profile
        || run.host_inspection != "passed"
        || run.helper_edit != "passed"
        || !complete_scenarios(&run.scenarios, extra)
    {
        return Err(format!("{relative} lacks a passing minimum Windows archive replay").into());
    }
    Ok(json!({
        "os_build": run.os_build,
        "profile": run.scenario_profile,
        "scenarios": run.scenarios.len(),
        "helper_sha256": run.helper_sha256,
        "host_inspection": run.host_inspection,
        "helper_edit": run.helper_edit,
        "passed": true,
    }))
}
