mod evidence;
mod extension;
mod inspection;
mod manifest;
mod package;
mod release;

use manifest::{BuildScope, Ci, RustStd, Target};
use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const HELP: &str = "hiewbie repository tasks

Usage:
  cargo xtask check
  cargo xtask build --target <rust-triple>
  cargo xtask targets
  cargo xtask extension pack --manifest <source.manifest> [--module <built.wasm>] --output <plugin.hxe>
  cargo xtask extension inspect <plugin.hxe> [--json]
  cargo xtask inspect --target <triple> --artifact <path> --commit <full-sha>
  cargo xtask validate-evidence --target <triple> --artifact <path> --commit <full-sha> --evidence <json>
  cargo xtask package --target <native-triple> --artifact <path> --commit <full-sha> --evidence <json> --archive <tar.gz|zip> [--helper <exe>]
  cargo xtask verify-package --target <native-triple> --artifact <path> --commit <full-sha> --evidence <json> --archive <tar.gz|zip> [--helper <exe>]
  cargo xtask notices --package <workspace-package> --target <triple> --output <new-directory>
  cargo xtask verify-release --commit <full-sha> --assets <directory> --evidence <directory>

check: manifest, HIEW distribution file names, format, lint, workspace tests and offline fuzz corpus.
build: locked target build with the selected environment; no runtime claim.
targets: validated target/runtime-intent JSON, including pending evidence.
extension: pack one deterministic HXE file, or inspect its metadata without execution.
inspect: hash and inspect metadata without running the artifact; JSON to stdout.
         Unsupported inspection, target mismatch or exceeded baseline fails.
validate-evidence: compare producer records with exact artifact bytes and commit.

package: create a deterministic native archive from matching inspected evidence.
         A target whose manifest row names a helper needs --helper.
verify-package: require minimum-runtime evidence and reconstruct exact archive bytes.
notices: write and verify the dependency notices for one package's target graph.
verify-release: require exactly the manifest's assets and SHA256SUMS, rebuild every
         native package, and match universal slices and browser reports. Run it
         from a clean checkout of the candidate, and again on published assets.
See docs/build-and-release.md for evidence schema, tool limits and producer trust.";

#[derive(Debug, PartialEq, Eq)]
enum Invocation {
    Help,
    Check,
    Build(String),
    Targets,
    Extension(extension::Request),
    Inspect {
        target: String,
        artifact: PathBuf,
        commit: String,
    },
    ValidateEvidence {
        target: String,
        artifact: PathBuf,
        commit: String,
        evidence: PathBuf,
    },
    Package {
        target: String,
        artifact: PathBuf,
        commit: String,
        evidence: PathBuf,
        archive: PathBuf,
        helper: Option<PathBuf>,
        verify: bool,
    },
    Notices {
        package: String,
        target: String,
        output: PathBuf,
    },
    VerifyRelease {
        commit: String,
        assets: PathBuf,
        evidence: PathBuf,
    },
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let args = env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|_| "arguments must be valid UTF-8")
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let invocation = parse_invocation(&args)?;
    if invocation == Invocation::Help {
        println!("{HELP}");
        return Ok(());
    }
    let root = workspace_root()?;
    let manifest = manifest::load(&root)?;
    match invocation {
        Invocation::Extension(request) => extension::run(request),
        Invocation::Package {
            target,
            artifact,
            commit,
            evidence,
            archive,
            helper,
            verify,
        } => {
            let summary = package::run(
                &root,
                &manifest,
                package::Request {
                    target: &target,
                    artifact: &artifact,
                    commit: &commit,
                    evidence: &evidence,
                    archive: &archive,
                    helper: helper.as_deref(),
                    verify,
                },
            )?;
            println!("{summary}");
            Ok(())
        }
        Invocation::VerifyRelease {
            commit,
            assets,
            evidence,
        } => {
            let summary = release::run(
                &root,
                &manifest,
                &release::Request {
                    commit: &commit,
                    assets: &assets,
                    evidence: &evidence,
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&summary)?);
            Ok(())
        }
        Invocation::Help => unreachable!("help returned before loading"),
        Invocation::Notices {
            package: application,
            target,
            output,
        } => {
            manifest.target(&target)?;
            let files = package::collect_notices(&root, &target, &application)?;
            package::verify_notices(&files)?;
            write_tree(&output, &files)
        }
        Invocation::Check => {
            check_reference_material(&root)?;
            run_cargo(&root, &["fmt", "--all", "--", "--check"], &BTreeMap::new())?;
            run_cargo(
                &root,
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--locked",
                    "--",
                    "-D",
                    "warnings",
                ],
                &BTreeMap::new(),
            )?;
            run_cargo(
                &root,
                &["test", "--workspace", "--locked"],
                &BTreeMap::new(),
            )?;
            run_cargo(
                &root,
                &[
                    "run",
                    "--locked",
                    "--offline",
                    "--package",
                    "hiewbie-fuzz-replay",
                    "--bin",
                    "replay",
                ],
                &BTreeMap::new(),
            )
        }
        Invocation::Build(triple) => {
            let target = manifest.target(&triple)?;
            let args = build_arguments(target)?;
            if target.build.scope == BuildScope::PortableCore {
                eprintln!(
                    "WebAssembly: portable core only; no browser frontend or archive is produced."
                );
            }
            eprintln!("Build prerequisites: {}", target.build.prerequisites);
            eprintln!(
                "Selected baseline: {} (runtime evidence pending)",
                target.runtime.id
            );
            run_cargo(&root, &args, &target.build.environment)
        }
        Invocation::Targets => {
            println!("{}", serde_json::to_string_pretty(&manifest)?);
            Ok(())
        }
        Invocation::Inspect {
            target,
            artifact,
            commit,
        } => {
            let report = inspection::inspect(&artifact, manifest.target(&target)?, &commit)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if report.status != inspection::InspectionStatus::Complete
                || report.baseline_verdict == inspection::BaselineVerdict::Exceeds
            {
                return Err("artifact inspection unsupported, mismatched, or exceeds baseline; see JSON diagnostics".into());
            }
            Ok(())
        }
        Invocation::ValidateEvidence {
            target,
            artifact,
            commit,
            evidence: path,
        } => {
            let target = manifest.target(&target)?;
            let identity =
                inspection::ArtifactIdentity::from_file(&artifact, &target.triple, &commit)?;
            let report = evidence::load(&path)?;
            evidence::validate(&manifest, target, &identity, &report)?;
            if let Some(inspection) = &report.inspection {
                inspection::validate_actual_header(&artifact, inspection)?;
            }
            if inspection::ArtifactIdentity::from_file(&artifact, &target.triple, &commit)?
                != identity
            {
                return Err("artifact changed during evidence validation".into());
            }
            println!(
                "{}",
                serde_json::json!({"valid": true, "identity": identity, "state": report.state,
                "scope": "Consistent trusted-producer evidence; not an authenticated attestation or full release gate."})
            );
            Ok(())
        }
    }
}

fn parse_invocation(args: &[String]) -> std::result::Result<Invocation, String> {
    match args {
        [] => Ok(Invocation::Help),
        [command] if matches!(command.as_str(), "help" | "--help" | "-h") => Ok(Invocation::Help),
        [command] if command == "check" => Ok(Invocation::Check),
        [command] if command == "targets" => Ok(Invocation::Targets),
        [command, rest @ ..] if command == "extension" => {
            extension::parse(rest).map(Invocation::Extension)
        }
        [command, flag, triple] if command == "build" && flag == "--target" => {
            Ok(Invocation::Build(triple.clone()))
        }
        [command, rest @ ..]
            if matches!(
                command.as_str(),
                "inspect" | "validate-evidence" | "package" | "verify-package"
            ) =>
        {
            let options = parse_options(rest)?;
            let expected = match command.as_str() {
                "inspect" => 3,
                "validate-evidence" => 4,
                // A target whose manifest row names a helper also takes --helper.
                _ => 5 + usize::from(options.contains_key("--helper")),
            };
            if options.len() != expected
                || (options.contains_key("--helper") && !command.ends_with("package"))
            {
                return Err("missing or extra inspection/evidence arguments".into());
            }
            let value = |key: &str| {
                options
                    .get(key)
                    .cloned()
                    .ok_or_else(|| format!("missing {key}"))
            };
            let target = value("--target")?;
            let artifact = PathBuf::from(value("--artifact")?);
            let commit = value("--commit")?;
            if !inspection::hex_identifier(&commit, 40) {
                return Err("--commit requires a full lowercase Git SHA".into());
            }
            if command == "inspect" {
                Ok(Invocation::Inspect {
                    target,
                    artifact,
                    commit,
                })
            } else if command == "validate-evidence" {
                Ok(Invocation::ValidateEvidence {
                    target,
                    artifact,
                    commit,
                    evidence: PathBuf::from(value("--evidence")?),
                })
            } else {
                Ok(Invocation::Package {
                    target,
                    artifact,
                    commit,
                    evidence: PathBuf::from(value("--evidence")?),
                    archive: PathBuf::from(value("--archive")?),
                    helper: options.get("--helper").map(PathBuf::from),
                    verify: command == "verify-package",
                })
            }
        }
        [command, rest @ ..] if command == "notices" => {
            let options = parse_options(rest)?;
            let value = |key: &str| {
                options
                    .get(key)
                    .cloned()
                    .ok_or_else(|| format!("missing {key}"))
            };
            if options.len() != 3 {
                return Err("notices needs --package, --target and --output".into());
            }
            Ok(Invocation::Notices {
                package: value("--package")?,
                target: value("--target")?,
                output: PathBuf::from(value("--output")?),
            })
        }
        [command, rest @ ..] if command == "verify-release" => {
            let options = parse_options(rest)?;
            let value = |key: &str| {
                options
                    .get(key)
                    .cloned()
                    .ok_or_else(|| format!("missing {key}"))
            };
            if options.len() != 3 {
                return Err("verify-release needs --commit, --assets and --evidence".into());
            }
            let commit = value("--commit")?;
            if !inspection::hex_identifier(&commit, 40) {
                return Err("--commit requires a full lowercase Git SHA".into());
            }
            Ok(Invocation::VerifyRelease {
                commit,
                assets: PathBuf::from(value("--assets")?),
                evidence: PathBuf::from(value("--evidence")?),
            })
        }
        _ => Err("invalid arguments; run cargo xtask --help".into()),
    }
}

fn parse_options(args: &[String]) -> std::result::Result<BTreeMap<String, String>, String> {
    if !args.len().is_multiple_of(2) {
        return Err("options require explicit values".into());
    }
    let mut result = BTreeMap::new();
    let (pairs, _) = args.as_chunks::<2>();
    for pair in pairs {
        if !matches!(
            pair[0].as_str(),
            "--target"
                | "--artifact"
                | "--commit"
                | "--evidence"
                | "--archive"
                | "--package"
                | "--output"
                | "--assets"
                | "--helper"
                | "--manifest"
                | "--module"
        ) || pair[1].is_empty()
            || result.insert(pair[0].clone(), pair[1].clone()).is_some()
        {
            return Err("unknown, empty or duplicate option".into());
        }
    }
    Ok(result)
}
/// Write files below a new directory without following existing paths.
fn write_tree(output: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    std::fs::create_dir(output)
        .map_err(|error| format!("cannot create new directory {}: {error}", output.display()))?;
    for (name, bytes) in files {
        let relative = Path::new(name);
        if relative.is_absolute()
            || relative
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err(format!("invalid notice path {name}").into());
        }
        let path = output.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| std::io::Write::write_all(&mut file, bytes))?;
    }
    Ok(())
}

/// Fail when a tracked file has a HIEW distribution name.
fn check_reference_material(root: &Path) -> Result<()> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "-z"])
        .output()?;
    if !output.status.success() {
        return Err("cannot list tracked files".into());
    }
    let tracked = String::from_utf8(output.stdout)?;
    let found: Vec<_> = tracked
        .split('\0')
        .filter(|path| package::is_reference_material(path))
        .collect();
    if !found.is_empty() {
        return Err(format!("HIEW distribution files are tracked: {}", found.join(", ")).into());
    }
    Ok(())
}

fn workspace_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "xtask must be directly below workspace root".into())
}
fn build_arguments(target: &Target) -> Result<Vec<&str>> {
    if target.build.rust_std == RustStd::NotDistributed {
        let reason = match &target.ci {
            Ci::Blocked { reason } => reason.as_str(),
            _ => "pinned standard library is not distributed",
        };
        return Err(format!("{} build is blocked: {reason}", target.triple).into());
    }
    let mut args = vec![
        "build",
        "--release",
        "--locked",
        "--package",
        &target.build.package,
        "--target",
        &target.triple,
    ];
    match target.build.scope {
        BuildScope::Application => args.extend(["--bin", "hiewbie"]),
        BuildScope::PortableCore => args.push("--lib"),
    }
    for helper in &target.build.helpers {
        if helper.target == target.triple {
            args.extend(["--package", &helper.package, "--bin", &helper.file]);
        }
    }
    Ok(args)
}
fn run_cargo(root: &Path, args: &[&str], environment: &BTreeMap<String, String>) -> Result<()> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    eprintln!("> cargo {}", args.join(" "));
    let status = Command::new(&cargo)
        .args(args)
        .envs(environment)
        .current_dir(root)
        .status()
        .map_err(|error| format!("cannot start {}: {error}", Path::new(&cargo).display()))?;
    if !status.success() {
        return Err(format!("cargo {} failed with {status}", args.join(" ")).into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).into()).collect()
    }
    #[test]
    fn command_arguments_remain_explicit() {
        for values in [
            vec!["build"],
            vec!["build", "--target"],
            vec!["check", "--all-features"],
            vec!["inspect", "--target", "x", "--target", "x"],
        ] {
            assert!(parse_invocation(&args(&values)).is_err());
        }
        let sha = "a".repeat(40);
        assert!(matches!(
            parse_invocation(&args(&[
                "inspect",
                "--artifact",
                "sample",
                "--commit",
                &sha,
                "--target",
                "x"
            ])),
            Ok(Invocation::Inspect { .. })
        ));
        assert!(parse_invocation(&args(&["package"])).is_err());
        assert_eq!(
            parse_invocation(&args(&[
                "notices",
                "--target",
                "t",
                "--package",
                "p",
                "--output",
                "o"
            ])),
            Ok(Invocation::Notices {
                package: "p".into(),
                target: "t".into(),
                output: "o".into(),
            })
        );
        for values in [
            vec!["notices", "--target", "t", "--package", "p"],
            vec![
                "notices",
                "--target",
                "t",
                "--package",
                "p",
                "--output",
                "o",
                "--commit",
                "c",
            ],
        ] {
            assert!(parse_invocation(&args(&values)).is_err());
        }
        let sha = "a".repeat(40);
        assert_eq!(
            parse_invocation(&args(&[
                "verify-release",
                "--commit",
                &sha,
                "--assets",
                "dist",
                "--evidence",
                "evidence",
            ])),
            Ok(Invocation::VerifyRelease {
                commit: sha.clone(),
                assets: "dist".into(),
                evidence: "evidence".into(),
            })
        );
        for values in [
            vec!["verify-release"],
            vec!["verify-release", "--commit", &sha, "--assets", "dist"],
            vec![
                "verify-release",
                "--commit",
                "HEAD",
                "--assets",
                "dist",
                "--evidence",
                "e",
            ],
            vec![
                "verify-release",
                "--commit",
                &sha,
                "--assets",
                "dist",
                "--evidence",
                "e",
                "--target",
                "t",
            ],
        ] {
            assert!(parse_invocation(&args(&values)).is_err());
        }
    }
    #[test]
    fn explicit_build_scope_and_blocker_are_preserved() {
        let manifest: manifest::Manifest =
            serde_json::from_str(include_str!("../../build/targets.json")).unwrap();
        let wasm = manifest.target("wasm32-unknown-unknown").unwrap();
        assert_eq!(
            build_arguments(wasm).unwrap(),
            [
                "build",
                "--release",
                "--locked",
                "--package",
                "hiewbie-core",
                "--target",
                "wasm32-unknown-unknown",
                "--lib"
            ]
        );
        let arm_freebsd = manifest.target("aarch64-unknown-freebsd").unwrap();
        assert_eq!(arm_freebsd.build.compiler, manifest.compiler);
        assert!(build_arguments(arm_freebsd).is_ok());
        let mac = manifest.target("aarch64-apple-darwin").unwrap();
        assert_eq!(
            build_arguments(mac).unwrap(),
            [
                "build",
                "--release",
                "--locked",
                "--package",
                "hiewbie",
                "--target",
                "aarch64-apple-darwin",
                "--bin",
                "hiewbie",
                "--package",
                "hiewbie-hem-portable",
                "--bin",
                "hiewbie-hem-portable-host",
            ]
        );
        let mut blocked = arm_freebsd.clone();
        blocked.build.rust_std = RustStd::NotDistributed;
        assert!(
            build_arguments(&blocked)
                .unwrap_err()
                .to_string()
                .contains("blocked")
        );
    }
    #[test]
    fn failed_subprocess_remains_failure() {
        let error = run_cargo(
            &workspace_root().unwrap(),
            &["--hiewbie-test-intentionally-invalid-option"],
            &BTreeMap::new(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("failed with"));
    }
}
