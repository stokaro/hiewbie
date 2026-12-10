//! Deterministic Unix tarballs from an already inspected executable.

mod notices;

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

use flate2::{Compression, GzBuilder};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    Result,
    evidence::{self, EvidenceState},
    inspection::{self, ArtifactIdentity, open_artifact},
    manifest::Manifest,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_EXECUTABLE: u64 = 64 * 1024 * 1024;
const MAX_NOTICE_BYTES: u64 = 2 * 1024 * 1024;

type Files = BTreeMap<String, Vec<u8>>;

pub struct Request<'a> {
    pub target: &'a str,
    pub artifact: &'a Path,
    pub commit: &'a str,
    pub evidence: &'a Path,
    pub archive: &'a Path,
    pub verify: bool,
}

#[derive(Serialize)]
struct Package {
    schema_version: u32,
    version: &'static str,
    identity: ArtifactIdentity,
    baseline_id: String,
    build_inputs: BTreeMap<String, String>,
    files: BTreeMap<String, FileRecord>,
}

#[derive(Serialize)]
struct FileRecord {
    size: usize,
    sha256: String,
    mode: u32,
}

pub fn run(root: &Path, manifest: &Manifest, request: Request<'_>) -> Result<()> {
    let target = manifest.target(request.target)?;
    if !target.artifact_template.ends_with(".tar.gz") {
        return Err("this package command supports native Unix tar.gz targets".into());
    }
    let archive_name = target.artifact_template.replace("{version}", VERSION);
    if request.archive.file_name().and_then(|name| name.to_str()) != Some(&archive_name) {
        return Err(format!("expected archive filename {archive_name}").into());
    }

    let report = evidence::load(request.evidence)?;
    require_state(report.state, request.verify)?;
    let executable = read_file(request.artifact, MAX_EXECUTABLE)?;
    let identity = ArtifactIdentity {
        target: target.triple.clone(),
        source_commit: request.commit.into(),
        sha256: sha256(&executable),
        size: executable.len() as u64,
    };
    evidence::validate(manifest, target, &identity, &report)?;
    let inspection = report
        .inspection
        .as_ref()
        .ok_or("package needs binary inspection")?;
    inspection::validate_actual_header(request.artifact, inspection)?;
    if ArtifactIdentity::from_file(request.artifact, request.target, request.commit)? != identity {
        return Err("artifact changed while checking the inspected header".into());
    }

    let mut files = notices::collect(root, request.target)?;
    notices::verify(&files)?;
    for name in ["LICENSE", "THIRD_PARTY_NOTICES.md", "Cargo.lock"] {
        files.insert(name.into(), read_file(&root.join(name), MAX_NOTICE_BYTES)?);
    }
    files.insert(
        "README.txt".into(),
        format!(
            "hiewbie {VERSION} for {target}\n\nInstall: put the hiewbie executable on your PATH.\nRemove: delete that copy.\nRun hiewbie --help for usage.\nRuntime: {runtime}\nArtifact identity and tested build inputs: package.json.\n",
            target = target.triple, runtime = target.build.native_libraries.join(", "),
        )
        .into_bytes(),
    );
    files.insert("hiewbie".into(), executable);
    reject_unexpected_content(&files, "hiewbie")?;
    let metadata = Package {
        schema_version: 1,
        version: VERSION,
        identity,
        baseline_id: inspection.baseline_id.clone(),
        build_inputs: report.build.ok_or("package needs build provenance")?.inputs,
        files: files
            .iter()
            .map(|(name, bytes)| {
                (
                    name.clone(),
                    FileRecord {
                        size: bytes.len(),
                        sha256: sha256(bytes),
                        mode: mode(name),
                    },
                )
            })
            .collect(),
    };
    files.insert("package.json".into(), serde_json::to_vec_pretty(&metadata)?);

    let parent = request
        .archive
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = archive_name
        .strip_suffix(".tar.gz")
        .ok_or("invalid tarball name")?;
    let (sha256, size) = if request.verify {
        let mut expected = ArchiveHash::default();
        write_archive(&mut expected, stem, &files)?;
        let mut actual = ArchiveHash::default();
        let mut archive = open_artifact(request.archive)?.take(expected.size + 1);
        io::copy(&mut archive, &mut actual)?;
        let expected = expected.finish();
        if actual.finish() != expected {
            return Err(
                "archive differs from the inspected executable and locked packaging inputs".into(),
            );
        }
        expected
    } else {
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        write_archive(file.as_file_mut(), stem, &files)?;
        file.as_file().sync_all()?;
        let mut hash = ArchiveHash::default();
        io::copy(&mut File::open(file.path())?, &mut hash)?;
        let result = hash.finish();
        file.persist_noclobber(request.archive)?;
        result
    };
    println!(
        "{}",
        serde_json::json!({
            "archive": archive_name,
            "sha256": sha256,
            "size": size,
            "identity": metadata.identity,
            "runtime_verified": request.verify,
        })
    );
    Ok(())
}

pub use notices::{collect_for as collect_notices, verify as verify_notices};

/// Whether a path names a file from the HIEW distribution. None may enter a
/// package or the repository: hiewbie ships only original and licensed code.
pub fn is_reference_material(path: &str) -> bool {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    if name.ends_with(".hem") {
        return true;
    }
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    stem.strip_prefix("hiew")
        .is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_digit()))
        && matches!(
            extension,
            "exe" | "hlp" | "ini" | "xlt" | "ord" | "chm" | "key"
        )
}

/// Packages carry one executable; every other file is text the reader can audit.
fn reject_unexpected_content(files: &Files, executable: &str) -> Result<()> {
    for (name, bytes) in files {
        if is_reference_material(name) {
            return Err(format!("{name} is HIEW distribution material").into());
        }
        if name != executable && std::str::from_utf8(bytes).is_err() {
            return Err(format!("{name} is not text; only {executable} may be binary").into());
        }
    }
    Ok(())
}

fn require_state(state: EvidenceState, verify: bool) -> Result<()> {
    if verify && state != EvidenceState::RuntimeVerified {
        return Err("package verification needs matching minimum-runtime evidence".into());
    }
    if !matches!(
        state,
        EvidenceState::Inspected | EvidenceState::RuntimeVerified
    ) {
        return Err("packaging needs matching inspected evidence".into());
    }
    Ok(())
}

fn write_archive(writer: impl Write, stem: &str, files: &Files) -> Result<()> {
    let mut gzip = GzBuilder::new()
        .mtime(0)
        .write(writer, Compression::default());
    let mut archive = tar::Builder::new(&mut gzip);
    for (name, bytes) in files {
        let mut header = tar::Header::new_ustar();
        header.set_size(bytes.len() as u64);
        header.set_mode(mode(name));
        header.set_mtime(0);
        header.set_uid(0);
        header.set_gid(0);
        archive.append_data(&mut header, format!("{stem}/{name}"), bytes.as_slice())?;
    }
    archive.finish()?;
    drop(archive);
    gzip.finish()?;
    Ok(())
}

fn mode(name: &str) -> u32 {
    if name == "hiewbie" { 0o755 } else { 0o644 }
}

fn read_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut result = Vec::new();
    open_artifact(path)?
        .take(limit + 1)
        .read_to_end(&mut result)?;
    if result.len() as u64 > limit {
        return Err(format!("package input {} exceeds {limit} bytes", path.display()).into());
    }
    Ok(result)
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Default)]
struct ArchiveHash {
    digest: Sha256,
    size: u64,
}

impl ArchiveHash {
    fn finish(self) -> (String, u64) {
        (format!("{:x}", self.digest.finalize()), self.size)
    }
}

impl Write for ArchiveHash {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.size = self
            .size
            .checked_add(buffer.len() as u64)
            .ok_or_else(|| io::Error::other("archive length overflow"))?;
        self.digest.update(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tarball_bytes_and_executable_mode_are_deterministic() {
        let files = BTreeMap::from([
            ("hiewbie".into(), b"binary".to_vec()),
            ("notices/dependency/LICENSE".into(), b"license".to_vec()),
        ]);
        let mut a = Vec::new();
        let mut b = Vec::new();
        write_archive(&mut a, "hiewbie-fixture", &files).unwrap();
        write_archive(&mut b, "hiewbie-fixture", &files).unwrap();
        assert_eq!(a, b);
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(a.as_slice()));
        let mut entries = archive.entries().unwrap();
        let binary = entries.next().unwrap().unwrap();
        assert_eq!(binary.path().unwrap(), Path::new("hiewbie-fixture/hiewbie"));
        assert_eq!(binary.header().mode().unwrap(), 0o755);
        let mut notice = entries.next().unwrap().unwrap();
        assert_eq!(notice.header().mode().unwrap(), 0o644);
        let mut bytes = Vec::new();
        notice.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"license");
        assert!(entries.next().is_none());
    }

    #[test]
    fn hiew_distribution_names_and_unexpected_binaries_are_rejected() {
        for name in [
            "hiew32.exe",
            "dir/HIEW.HLP",
            "hiew8.ini",
            "Hiew.xlt",
            "hiew.ord",
            "x\\hiew32.key",
            "a.hem",
        ] {
            assert!(is_reference_material(name), "{name}");
        }
        for name in [
            "hiewbie",
            "hiewbie.exe",
            "hiew-8.63.md",
            "hiewbie.ini",
            "notices/hem.txt",
        ] {
            assert!(!is_reference_material(name), "{name}");
        }
        let mut files = BTreeMap::from([
            ("hiewbie".into(), vec![0, 159, 146, 150]),
            ("LICENSE".into(), b"text".to_vec()),
        ]);
        assert!(reject_unexpected_content(&files, "hiewbie").is_ok());
        files.insert("notices/blob".into(), vec![0xff, 0xfe]);
        assert!(reject_unexpected_content(&files, "hiewbie").is_err());
        files.remove("notices/blob");
        files.insert("hiew32.ini".into(), b"[HiewIni]".to_vec());
        assert!(reject_unexpected_content(&files, "hiewbie").is_err());
    }

    #[test]
    fn incomplete_evidence_cannot_qualify_the_archive() {
        assert!(require_state(EvidenceState::Built, false).is_err());
        assert!(require_state(EvidenceState::Inspected, false).is_ok());
        assert!(require_state(EvidenceState::Inspected, true).is_err());
        assert!(require_state(EvidenceState::RuntimeVerified, true).is_ok());
    }
}
