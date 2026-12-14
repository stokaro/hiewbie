//! Standalone HXE authoring commands, shared with the repository's `xtask`.
//!
//! All inspection and loader checks are non-executing. A guest ABI value and
//! actual runtime behavior are intentionally outside this tool's contract.

mod cli;
mod files;

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::{error::Error, fmt};

use hiewbie_core::extensions::{
    Artifact, Descriptor, MAX_ARTIFACT_BYTES, MAX_MANIFEST_BYTES, MAX_MODULE_BYTES,
};
use hiewbie_plugin::Plugin;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub use cli::{Request, UsageError, parse};

/// A format, validation, checksum, or filesystem failure (CLI exit code 1).
#[derive(Debug)]
pub struct RuntimeError(String);

impl fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for RuntimeError {}

impl From<io::Error> for RuntimeError {
    fn from(cause: io::Error) -> Self {
        Self(cause.to_string())
    }
}

impl From<serde_json::Error> for RuntimeError {
    fn from(cause: serde_json::Error) -> Self {
        Self(cause.to_string())
    }
}

fn error(message: impl Into<String>) -> RuntimeError {
    RuntimeError(message.into())
}

/// Execute a parsed command. Reports go to stdout; diagnostics go to stderr.
pub fn run(request: Request) -> Result<(), RuntimeError> {
    match request {
        Request::Help(command) => {
            io::stdout()
                .lock()
                .write_all(cli::help(command.as_deref()).as_bytes())?;
            Ok(())
        }
        Request::Version => {
            writeln!(io::stdout().lock(), "hxe {}", env!("CARGO_PKG_VERSION"))?;
            Ok(())
        }
        Request::Pack {
            manifest,
            module,
            output,
            force,
            check,
        } => pack(&manifest, module.as_deref(), &output, force, check),
        Request::Unpack {
            artifact,
            output_dir,
            force,
        } => unpack(&artifact, &output_dir, force),
        Request::Validate { artifacts, json } => validate(&artifacts, json),
        Request::Info {
            artifact,
            json,
            manifest,
        } => {
            let result = info(&artifact, json, manifest);
            if json && let Err(cause) = &result {
                write_json(
                    &json!({"output_schema": 1, "path": artifact.to_string_lossy(), "error": cause.to_string()}),
                )?;
            }
            result
        }
        Request::Checksum {
            artifact,
            expect,
            json,
        } => checksum(&artifact, expect.as_deref(), json),
    }
}

fn package<'a>(path: &Path, bytes: &'a [u8]) -> Result<Artifact<'a>, RuntimeError> {
    Artifact::parse(bytes).map_err(|cause| error(format!("{}: {cause}", path.display())))
}

fn static_validation(package: &Artifact<'_>) -> Result<(), RuntimeError> {
    if let Descriptor::Analysis(manifest) = &package.descriptor {
        // load prepares/compiles and checks declarations and signatures. It
        // does not instantiate the guest or call its hiewbie_abi export.
        Plugin::load(package.bytes(), manifest)
            .map_err(|cause| error(format!("static plugin validation: {cause}")))?;
    }
    Ok(())
}

fn pack(
    manifest_path: &Path,
    module_path: Option<&Path>,
    output: &Path,
    force: bool,
    check: bool,
) -> Result<(), RuntimeError> {
    files::require_hxe(output)?;
    let source = files::read_bounded(manifest_path, MAX_MANIFEST_BYTES)?;
    let manifest = std::str::from_utf8(&source).map_err(|cause| {
        error(format!(
            "{}: manifest is not UTF-8: {cause}",
            manifest_path.display()
        ))
    })?;
    let module = module_path
        .map(|path| files::read_bounded(path, MAX_MODULE_BYTES))
        .transpose()?;
    let bytes = hiewbie_core::extensions::pack(manifest, module.as_deref())
        .map_err(|cause| error(format!("{}: {cause}", manifest_path.display())))?;
    let artifact = package(output, &bytes)?;
    static_validation(&artifact)?;
    if check {
        let actual = files::read_bounded(output, MAX_ARTIFACT_BYTES)?;
        if actual != bytes {
            return Err(error(format!(
                "{} differs from the packed inputs",
                output.display()
            )));
        }
        writeln!(
            io::stdout().lock(),
            "{}: matches ({} bytes)",
            output.display(),
            bytes.len()
        )?;
        return Ok(());
    }
    let mut inputs = vec![manifest_path];
    inputs.extend(module_path);
    files::preflight(output, &inputs, force)?;
    let temporary = files::stage(output, &bytes)?;
    files::publish(temporary, output, &inputs, force)?;
    writeln!(
        io::stdout().lock(),
        "{} ({} bytes)",
        output.display(),
        bytes.len()
    )?;
    Ok(())
}

fn unpack(artifact_path: &Path, output_dir: &Path, force: bool) -> Result<(), RuntimeError> {
    files::require_hxe(artifact_path)?;
    let bytes = files::read_bounded(artifact_path, MAX_ARTIFACT_BYTES)?;
    let artifact = package(artifact_path, &bytes)?;
    files::require_output_directory(output_dir)?;
    let manifest_path = output_dir.join("extension.manifest");
    let module_path = output_dir.join("module.wasm");
    let inputs = [artifact_path];
    // Preflight both paths before staging or publishing either file.
    files::preflight(&manifest_path, &inputs, force)?;
    files::preflight(&module_path, &inputs, force)?;
    fs::create_dir_all(output_dir)
        .map_err(|cause| error(format!("{}: {cause}", output_dir.display())))?;
    let module = artifact.module_bytes();
    let manifest_temporary = files::stage(&manifest_path, artifact.manifest().as_bytes())?;
    let module_temporary = files::stage(&module_path, &module)?;
    // Files can change while staging: do the pair preflight once more before
    // the first publication. Each rename is atomic; the pair is not a transaction.
    files::require_output_directory(output_dir)?;
    files::preflight(&manifest_path, &inputs, force)?;
    files::preflight(&module_path, &inputs, force)?;
    files::publish(manifest_temporary, &manifest_path, &inputs, force)?;
    files::publish(module_temporary, &module_path, &inputs, force)?;
    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "{} ({} bytes)",
        manifest_path.display(),
        artifact.manifest().len()
    )?;
    writeln!(stdout, "{} ({} bytes)", module_path.display(), module.len())?;
    Ok(())
}

fn validate_one(path: &Path) -> Result<String, RuntimeError> {
    files::require_hxe(path)?;
    let bytes = files::read_bounded(path, MAX_ARTIFACT_BYTES)?;
    let artifact = package(path, &bytes)?;
    static_validation(&artifact)?;
    Ok(hex(&artifact.sha256()))
}

fn validate(paths: &[PathBuf], json_output: bool) -> Result<(), RuntimeError> {
    let mut failures = 0;
    let mut reports = Vec::with_capacity(paths.len());
    for path in paths {
        match validate_one(path) {
            Ok(digest) => {
                if json_output {
                    reports.push(json!({
                        "path": path.to_string_lossy(), "valid": true,
                        "error": null, "artifact_sha256": digest,
                    }));
                } else {
                    writeln!(
                        io::stdout().lock(),
                        "{}: valid (static checks; guest not executed)",
                        path.display()
                    )?;
                }
            }
            Err(cause) => {
                failures += 1;
                writeln!(io::stderr().lock(), "{}: {cause}", path.display())?;
                if json_output {
                    reports.push(json!({
                        "path": path.to_string_lossy(), "valid": false,
                        "error": cause.to_string(), "artifact_sha256": null,
                    }));
                }
            }
        }
    }
    if json_output {
        write_json(&json!({
            "output_schema": 1, "valid": failures == 0, "files": reports,
        }))?;
    }
    if failures > 0 {
        return Err(error(format!(
            "static validation failed for {failures} of {} files",
            paths.len()
        )));
    }
    Ok(())
}

fn info(path: &Path, json_output: bool, raw_manifest: bool) -> Result<(), RuntimeError> {
    files::require_hxe(path)?;
    let bytes = files::read_bounded(path, MAX_ARTIFACT_BYTES)?;
    let artifact = package(path, &bytes)?;
    if raw_manifest {
        io::stdout()
            .lock()
            .write_all(artifact.manifest().as_bytes())?;
        return Ok(());
    }
    let (kind, version) = match &artifact.descriptor {
        Descriptor::Analysis(manifest) => ("plugin", Some(manifest.version.as_str())),
        Descriptor::Operation(_) => ("operation", None),
        Descriptor::Keys(_) => ("key-map", None),
    };
    let module_bytes = artifact.module_bytes().len();
    let digest = hex(&artifact.sha256());
    if json_output {
        let mut declarations: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for line in artifact.manifest().lines().skip(1) {
            if let Some((key, value)) = line.split_once('=') {
                declarations.entry(key).or_default().push(value);
            }
        }
        write_json(&json!({
            "output_schema": 1,
            "kind": kind,
            "id": artifact.descriptor.id(),
            "name": artifact.descriptor.name(),
            "version": version,
            "wasm_version": 1,
            "manifest_schema": 4,
            "guest_abi": null,
            "artifact_sha256": digest,
            "artifact_bytes": bytes.len(),
            "module_bytes": module_bytes,
            "manifest_bytes": artifact.manifest().len(),
            "manifest": artifact.manifest(),
            "declarations": declarations,
        }))?;
    } else {
        let mut stdout = io::stdout().lock();
        writeln!(
            stdout,
            "{} ({kind}, {})",
            artifact.descriptor.name(),
            artifact.descriptor.id()
        )?;
        if let Some(version) = version {
            writeln!(stdout, "Extension version: {version}")?;
        }
        writeln!(
            stdout,
            "Wasm binary version: 1\nManifest schema: 4\nGuest ABI: not evaluated"
        )?;
        writeln!(
            stdout,
            "Bytes: artifact={}, module={module_bytes}, manifest={}",
            bytes.len(),
            artifact.manifest().len()
        )?;
        writeln!(stdout, "SHA-256: {digest}\n")?;
        stdout.write_all(artifact.manifest().as_bytes())?;
    }
    Ok(())
}

fn checksum(path: &Path, expected: Option<&str>, json_output: bool) -> Result<(), RuntimeError> {
    let result = hash_file(path);
    let actual = match result {
        Ok(actual) => actual,
        Err(cause) => {
            if json_output {
                write_json(
                    &json!({"output_schema": 1, "path": path.to_string_lossy(), "error": cause.to_string()}),
                )?;
            }
            return Err(cause);
        }
    };
    let matches = expected.map(|expected| actual.eq_ignore_ascii_case(expected));
    if json_output {
        write_json(&json!({
            "output_schema": 1, "path": path.to_string_lossy(), "algorithm": "sha256",
            "sha256": actual, "expected": expected, "matches": matches,
        }))?;
    } else {
        // sha256sum escapes newline and backslash in paths and prefixes those
        // records with a backslash; use the same unambiguous text convention.
        let path = path.to_string_lossy();
        let escaped = path.contains(['\\', '\n', '\r']);
        let path = path
            .replace('\\', "\\\\")
            .replace('\n', "\\n")
            .replace('\r', "\\r");
        writeln!(
            io::stdout().lock(),
            "{}{actual}  {path}",
            if escaped { "\\" } else { "" }
        )?;
    }
    if matches == Some(false) {
        return Err(error(format!(
            "{}: SHA-256 mismatch: expected {}, actual {actual}",
            path.display(),
            expected.unwrap_or_default()
        )));
    }
    Ok(())
}

fn hash_file(path: &Path) -> Result<String, RuntimeError> {
    let mut file = files::open_regular(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = match file.read(&mut buffer) {
            Ok(count) => count,
            Err(cause) if cause.kind() == io::ErrorKind::Interrupted => continue,
            Err(cause) => return Err(error(format!("{}: {cause}", path.display()))),
        };
        if count == 0 {
            return Ok(hex(&digest.finalize()));
        }
        digest.update(&buffer[..count]);
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(DIGITS[usize::from(byte >> 4)] as char);
        result.push(DIGITS[usize::from(byte & 15)] as char);
    }
    result
}

fn write_json(value: &Value) -> Result<(), RuntimeError> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer_pretty(&mut stdout, value)?;
    writeln!(stdout)?;
    Ok(())
}
