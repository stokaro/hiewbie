//! Match the release site and its dependency notices to both replay reports.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::Value;

use super::super::{BROWSER_CHANNEL, archive};
use super::{Candidate, Contract, Result, Target};

#[derive(Deserialize, PartialEq, Eq)]
pub(super) struct Build {
    pub(super) commit: String,
    channel: String,
    #[serde(default)]
    legacy_hem: bool,
    #[serde(flatten)]
    metadata: BTreeMap<String, Value>,
}

pub(super) struct Site {
    pub(super) build: Build,
    pub(super) asset_count: usize,
    pub(super) notice_count: usize,
    pub(super) notice_packages: usize,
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
    locked_source: String,
    source_revision: Option<String>,
    notices: Vec<String>,
}

pub(super) fn inspect(
    candidate: &Candidate<'_>,
    commit: &str,
    target: &Target,
    contract: &Contract,
) -> Result<Site> {
    let name = candidate.name;
    let files = archive::read_zip(candidate.bytes)?;
    let member = |path: &str| -> Result<&[u8]> {
        files
            .get(path)
            .map(|entry| entry.bytes.as_slice())
            .filter(|bytes| !bytes.is_empty())
            .ok_or_else(|| format!("browser archive {name} lacks {path}").into())
    };
    let build: Build = serde_json::from_slice(member("build-info.json")?).map_err(|error| {
        format!("browser archive {name} has an invalid build-info.json: {error}")
    })?;
    if build.commit != commit {
        return Err(format!(
            "browser archive {name} was built from {}, expected {commit}",
            build.commit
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
    if !build.legacy_hem {
        return Err(format!("browser archive {name} must enable legacy_hem").into());
    }
    for path in contract.editor_assets.iter().chain(&contract.hem_assets) {
        member(path)?;
    }
    for module in ["hiewbie_web.wasm", "hiewbie_hem_browser.wasm"] {
        if !member(module)?.starts_with(b"\0asm\x01\0\0\0") {
            return Err(format!(
                "browser archive {name} has an invalid WebAssembly module {module}"
            )
            .into());
        }
    }

    let inventory: NoticeInventory = serde_json::from_slice(member("notices/inventory.json")?)
        .map_err(|error| format!("browser notice inventory is invalid: {error}"))?;
    if inventory.application != "hiewbie-web"
        || inventory.target != target.triple
        || inventory.registry_packages.is_empty()
    {
        return Err("browser notice inventory describes another graph or no packages".into());
    }
    let mut listed = BTreeSet::new();
    for path in &contract.fixed_notices {
        member(path)?;
        listed.insert(path.as_str());
    }
    let mut packages = BTreeSet::new();
    for package in &inventory.registry_packages {
        if package.notices.is_empty()
            || package.package.is_empty()
            || package.version.is_empty()
            || package.locked_source.is_empty()
            || !packages.insert((&package.package, &package.version, &package.locked_source))
            || (package.locked_source.starts_with("path+")
                && package.source_revision.as_deref().is_none_or(str::is_empty))
        {
            return Err(format!(
                "invalid browser notice record for {} {}",
                package.package, package.version
            )
            .into());
        }
        for notice in &package.notices {
            if !notice.starts_with("notices/") || !listed.insert(notice.as_str()) {
                return Err(format!("invalid or reused browser notice {notice}").into());
            }
            member(notice)?;
        }
    }
    if let Some(path) = files
        .keys()
        .find(|path| path.starts_with("notices/") && !listed.contains(path.as_str()))
    {
        return Err(format!("unlisted browser notice {path}").into());
    }
    Ok(Site {
        build,
        asset_count: files.len(),
        notice_count: listed.len(),
        notice_packages: inventory.registry_packages.len(),
    })
}
