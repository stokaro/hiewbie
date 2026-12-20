//! The browser producer runs the same HEM-enabled ZIP in two Linux x64 browsers.
//! Keep its archive and scenario requirements in sync with the Python producer via
//! scripts/test_qualify_browser_archive.py.

mod site;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    CURRENT_BROWSER, Candidate, MAX_RECORD, MINIMUM_BROWSER, Request, Result, Target,
    hex_identifier, read_bounded, sha256,
};
use crate::manifest::{version, version_exceeds};
use site::Site;

#[derive(Deserialize)]
struct Contract {
    editor_assets: Vec<String>,
    hem_assets: Vec<String>,
    fixed_notices: Vec<String>,
    editor_checks: Vec<String>,
    hem_checks: Vec<String>,
}

#[derive(Deserialize)]
struct Report {
    schema: u32,
    artifact: Artifact,
    environment: Host,
    fixture: Fixture,
    hem_fixture: Fixture,
    hem_evidence: BTreeMap<String, Input>,
    browser: Browser,
    result: Outcome,
}

#[derive(Deserialize)]
struct Artifact {
    sha256: String,
    size: u64,
    build: site::Build,
    asset_count: usize,
    notice_count: usize,
    notice_packages: usize,
}

#[derive(Deserialize)]
struct Host {
    system: String,
    machine: String,
}

#[derive(Deserialize)]
struct Browser {
    family: String,
    version: String,
    process_sandbox: String,
}

#[derive(Deserialize, PartialEq, Eq)]
struct Input {
    sha256: String,
    size: u64,
}

#[derive(Deserialize)]
struct Fixture {
    id: String,
    path: String,
    sha256: String,
    required_checks: Vec<String>,
}

#[derive(Deserialize)]
struct Outcome {
    status: String,
    exit_code: Option<i64>,
    checks: BTreeMap<String, bool>,
    replays: BTreeMap<String, Replay>,
}

#[derive(Deserialize)]
struct Replay {
    status: String,
    exit_code: Option<i64>,
}

impl Browser {
    fn check(&self, file: &str, minimum: &str, host: &Host) -> Result<()> {
        if self.family != "Google Chrome" || host.system != "Linux" || host.machine != "x86_64" {
            return Err(format!("{file} must qualify Google Chrome on Linux x86_64").into());
        }
        if version(&self.version).is_none_or(|v| v.len() != 4) {
            return Err(format!("{file} reports an invalid browser version").into());
        }
        if file == MINIMUM_BROWSER {
            if self.version != minimum {
                return Err(format!(
                    "{file} tested Chrome {}, not the selected minimum {minimum}",
                    self.version
                )
                .into());
            }
        } else if !version_exceeds(&self.version, minimum) {
            return Err(
                format!("{file} needs a separate current Chrome run above {minimum}").into(),
            );
        }
        // Only the pinned Chrome for Testing run may require the CI exception.
        if self.process_sandbox != "browser-default"
            && !(file == MINIMUM_BROWSER
                && self.process_sandbox == "disabled-for-unprivileged-runner")
        {
            return Err(format!("{file} has an unexpected browser sandbox setting").into());
        }
        Ok(())
    }
}

impl Fixture {
    fn check(&self, root: &Path, file: &str, id: &str, script: &str) -> Result<()> {
        // Read only the fixed checkout path, never a path supplied by a report.
        if self.id != id
            || self.path != script
            || self.sha256 != sha256(&read_bounded(&root.join(script), MAX_RECORD)?)
        {
            return Err(format!("{file} does not identify the checked-out {script}").into());
        }
        Ok(())
    }

    fn covers<'a>(
        &self,
        mut required: impl Iterator<Item = &'a String>,
        checks: &BTreeMap<String, bool>,
    ) -> bool {
        let names: BTreeSet<_> = self.required_checks.iter().collect();
        names.len() == self.required_checks.len()
            && required.all(|name| names.contains(name))
            && names.iter().all(|name| checks.get(*name) == Some(&true))
    }
}

impl Report {
    fn check_results(&self, contract: &Contract) -> bool {
        let result = &self.result;
        let editor = contract.editor_checks.iter();
        let hem = contract.hem_checks.iter();
        result.status == "passed"
            && result.exit_code == Some(0)
            && result.checks.values().all(|passed| *passed)
            && self
                .fixture
                .covers(editor.chain(hem.clone()), &result.checks)
            && self.hem_fixture.covers(hem, &result.checks)
            && ["editor", "legacy_hem"]
                .iter()
                .all(|key| result.replays.contains_key(*key))
            && result
                .replays
                .values()
                .all(|run| run.status == "passed" && run.exit_code == Some(0))
    }

    fn check_inputs(&self) -> bool {
        [
            "PeEntryPointHere 1.05",
            "XorBlock 1.00",
            "HIEWBIE_HEM_PE_INPUT",
            "HIEWBIE_HEM_XOR_INPUT",
        ]
        .iter()
        .all(|key| {
            self.hem_evidence
                .get(*key)
                .is_some_and(|input| input.size > 0 && hex_identifier(&input.sha256, 64))
        })
    }
}

pub(super) fn verify(
    root: &Path,
    target: &Target,
    candidate: &Candidate<'_>,
    request: &Request<'_>,
) -> Result<Value> {
    let contract: Contract =
        serde_json::from_str(include_str!("../../../build/browser-replay.json"))?;
    let site = site::inspect(candidate, request.commit, target, &contract)?;
    let minimum = target
        .runtime
        .minimum_versions
        .get("chrome")
        .ok_or("the browser target selects a minimum Chrome version")?;
    let mut tested = Vec::new();
    let mut inputs = None;
    for file in [CURRENT_BROWSER, MINIMUM_BROWSER] {
        let path = request.evidence.join(file);
        if !path.is_file() {
            return Err(format!("release evidence lacks {file}").into());
        }
        let report: Report = serde_json::from_slice(&read_bounded(&path, MAX_RECORD)?)
            .map_err(|error| format!("{file} is invalid: {error}"))?;
        if report.schema != 1 || report.artifact.build.commit != request.commit {
            return Err(format!(
                "{file} is stale: it names commit {}",
                report.artifact.build.commit
            )
            .into());
        }
        if !report.artifact.matches(&site, candidate) {
            return Err(format!("{file} qualified another browser archive or inventory").into());
        }
        report.browser.check(file, minimum, &report.environment)?;
        report.fixture.check(
            root,
            file,
            "packaged-browser-replay-v1",
            "scripts/web_smoke.mjs",
        )?;
        report.hem_fixture.check(
            root,
            file,
            "packaged-original-hem-replay-v1",
            "scripts/hem_browser_smoke.mjs",
        )?;
        if !report.check_results(&contract) {
            return Err(format!("{file} has no passing browser replay").into());
        }
        if !report.check_inputs()
            || inputs
                .as_ref()
                .is_some_and(|first| first != &report.hem_evidence)
        {
            return Err(format!("{file} lacks matching browser HEM inputs").into());
        }
        inputs = Some(report.hem_evidence);
        let browser = report.browser;
        tested.push(json!({"family": browser.family, "version": browser.version}));
    }
    Ok(json!({
        "kind": "browser",
        "target": target.triple,
        "notice_packages": site.notice_packages,
        "browsers": tested,
    }))
}

impl Artifact {
    fn matches(&self, site: &Site, candidate: &Candidate<'_>) -> bool {
        self.sha256 == candidate.digest
            && self.size == candidate.bytes.len() as u64
            && self.build == site.build
            && self.asset_count == site.asset_count
            && self.notice_count == site.notice_count
            && self.notice_packages == site.notice_packages
    }
}
