//! Static validation and explicitly requested guest ABI probes.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hiewbie_core::extensions::{Artifact, Descriptor, MAX_ARTIFACT_BYTES};
use hiewbie_plugin::{AbiProbeError, Plugin};
use serde_json::json;

use crate::{RuntimeError, error, files, hex, package, write_json};

enum Probe {
    NotRequested,
    NotRun,
    NotApplicable,
    Checked(Result<i32, AbiProbeError>),
}

impl Probe {
    fn status(&self) -> &'static str {
        match self {
            Self::NotRequested => "not_requested",
            Self::NotRun => "not_run",
            Self::NotApplicable => "not_applicable",
            Self::Checked(Ok(_)) => "supported",
            Self::Checked(Err(cause)) => match cause {
                AbiProbeError::UnsupportedVersion(_) => "unsupported",
                AbiProbeError::Incompatible { .. } => "incompatible",
                AbiProbeError::HostCall { .. } => "host_call",
                AbiProbeError::Fuel => "fuel_exhausted",
                AbiProbeError::ResourceLimit => "resource_limit",
                AbiProbeError::Trap => "trap",
                AbiProbeError::Instantiation => "instantiation_failed",
            },
        }
    }

    fn abi(&self) -> Option<i32> {
        match self {
            Self::Checked(Ok(abi)) => Some(*abi),
            Self::Checked(Err(cause)) => cause.abi(),
            _ => None,
        }
    }

    fn failure(&self) -> Option<String> {
        match self {
            Self::Checked(Err(cause)) => Some(cause.to_string()),
            _ => None,
        }
    }
}

/// Compile and check a plugin without instantiating or calling it. Retain the
/// prepared module so an explicit probe does not need another loader or read.
pub(super) fn prepare(artifact: &Artifact<'_>) -> Result<Option<Plugin>, RuntimeError> {
    match &artifact.descriptor {
        Descriptor::Analysis(manifest) => Plugin::load(artifact.bytes(), manifest)
            .map(Some)
            .map_err(|cause| error(format!("static plugin validation: {cause}"))),
        _ => Ok(None),
    }
}

fn validate_one(path: &Path, probe_abi: bool) -> Result<(String, Probe), RuntimeError> {
    files::require_hxe(path)?;
    let bytes = files::read_bounded(path, MAX_ARTIFACT_BYTES)?;
    let artifact = package(path, &bytes)?;
    let plugin = prepare(&artifact)?;
    let digest = hex(&artifact.sha256());
    let probe = if probe_abi {
        match plugin {
            Some(plugin) => Probe::Checked(plugin.probe_abi()),
            None => Probe::NotApplicable,
        }
    } else {
        Probe::NotRequested
    };
    Ok((digest, probe))
}

pub(super) fn validate(
    paths: &[PathBuf],
    json_output: bool,
    probe_abi: bool,
) -> Result<(), RuntimeError> {
    let mut failures = 0;
    let mut reports = Vec::with_capacity(paths.len());
    for path in paths {
        let (digest, probe, failure) = match validate_one(path, probe_abi) {
            Ok((digest, probe)) => {
                let failure = probe.failure();
                (Some(digest), probe, failure)
            }
            Err(cause) => (
                None,
                if probe_abi {
                    Probe::NotRun
                } else {
                    Probe::NotRequested
                },
                Some(cause.to_string()),
            ),
        };
        if let Some(cause) = &failure {
            failures += 1;
            writeln!(io::stderr().lock(), "{}: {cause}", path.display())?;
        } else if !json_output {
            let mut stdout = io::stdout().lock();
            match &probe {
                Probe::Checked(Ok(abi)) => writeln!(
                    stdout,
                    "{}: valid (static checks; ABI {abi} supported; ABI probe only)",
                    path.display()
                )?,
                Probe::NotApplicable => writeln!(
                    stdout,
                    "{}: valid (static checks; guest ABI not applicable)",
                    path.display()
                )?,
                _ => writeln!(
                    stdout,
                    "{}: valid (static checks; guest not executed)",
                    path.display()
                )?,
            }
        }
        if json_output {
            reports.push(json!({
                "path": path.to_string_lossy(), "valid": failure.is_none(),
                "error": failure, "artifact_sha256": digest,
                "abi_probe": {"status": probe.status(), "guest_abi": probe.abi()},
            }));
        }
    }
    if json_output {
        write_json(&json!({
            "output_schema": 1, "valid": failures == 0, "files": reports,
        }))?;
    }
    if failures > 0 {
        let kind = if probe_abi {
            "validation"
        } else {
            "static validation"
        };
        return Err(error(format!(
            "{kind} failed for {failures} of {} files",
            paths.len()
        )));
    }
    Ok(())
}
