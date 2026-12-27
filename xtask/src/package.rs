//! Deterministic Unix tarballs and Windows ZIP archives from an already
//! inspected executable.

mod helper;
mod notices;

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

use flate2::{Compression, Crc, GzBuilder, write::DeflateEncoder};
use hiewbie_core::patch::hex;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    Result,
    evidence::{self, EvidenceState},
    inspection::{self, ArtifactIdentity, open_artifact},
    manifest::{Manifest, System},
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
    /// The helper program the target's manifest row names, if any.
    pub helper: Option<&'a Path>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    TarGz,
    Zip,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::TarGz => ".tar.gz",
            Self::Zip => ".zip",
        }
    }
}

pub fn run(root: &Path, manifest: &Manifest, request: Request<'_>) -> Result<serde_json::Value> {
    let target = manifest.target(request.target)?;
    let windows = target.runtime.system == System::Windows;
    let format = match (windows, &target.artifact_template) {
        (false, template) if template.ends_with(".tar.gz") => Format::TarGz,
        (true, template) if template.ends_with(".zip") => Format::Zip,
        _ => {
            return Err("package supports native tar.gz archives and Windows ZIP archives".into());
        }
    };
    let executable_name = if windows { "hiewbie.exe" } else { "hiewbie" };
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

    let helpers = &target.build.helpers;
    let helper = match (helpers.as_slice(), request.helper) {
        ([], None) => None,
        ([helper], Some(path)) => {
            let bytes = read_file(path, MAX_EXECUTABLE)?;
            helper::check(&bytes, helper, target)
                .map_err(|error| format!("{}: {error}", helper.file))?;
            Some((helper, bytes))
        }
        ([], Some(_)) => {
            return Err(format!("{} archives carry no helper", target.triple).into());
        }
        ([helper, ..], None) => {
            return Err(format!(
                "{} archives need --helper with {}",
                target.triple, helper.file
            )
            .into());
        }
        _ => return Err("package supports one helper per target".into()),
    };

    let mut files = notices::collect(root, request.target, helpers)?;
    notices::verify(&files)?;
    for name in ["LICENSE", "THIRD_PARTY_NOTICES.md", "Cargo.lock"] {
        files.insert(name.into(), read_file(&root.join(name), MAX_NOTICE_BYTES)?);
    }
    let helper_note = helper
        .as_ref()
        .map(|(helper, _)| {
            format!(
                "Keep {file} next to {executable_name}: {purpose}\n",
                file = helper.file,
                purpose = helper.purpose
            )
        })
        .unwrap_or_default();
    files.insert(
        "README.txt".into(),
        format!(
            "hiewbie {VERSION} for {target}\n\nInstall: put {executable_name} on your PATH.\n{helper_note}Remove: delete that copy.\nRun hiewbie --help for usage.\nRuntime: {runtime}\nSource commit: {commit}\nArtifact identity and tested build inputs: package.json.\n",
            target = target.triple, runtime = target.build.native_libraries.join(", "),
            commit = request.commit,
        )
        .into_bytes(),
    );
    files.insert(executable_name.into(), executable);
    let mut binaries = vec![executable_name];
    if let Some((helper, bytes)) = helper {
        files.insert(helper.file.clone(), bytes);
        binaries.push(&helper.file);
    }
    reject_unexpected_content(&files, &binaries)?;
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
        .strip_suffix(format.extension())
        .ok_or("invalid archive name")?;
    let (sha256, size) = if request.verify {
        let mut expected = ArchiveHash::default();
        write_archive(&mut expected, format, stem, &files)?;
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
        write_archive(file.as_file_mut(), format, stem, &files)?;
        file.as_file().sync_all()?;
        let mut hash = ArchiveHash::default();
        io::copy(&mut File::open(file.path())?, &mut hash)?;
        let result = hash.finish();
        file.persist_noclobber(request.archive)?;
        result
    };
    Ok(serde_json::json!({
        "archive": archive_name,
        "sha256": sha256,
        "size": size,
        "identity": metadata.identity,
        "runtime_verified": request.verify,
    }))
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

/// Packages carry the editor and the helpers its manifest row names; every
/// other file is text the reader can audit.
fn reject_unexpected_content(files: &Files, binaries: &[&str]) -> Result<()> {
    for (name, bytes) in files {
        if is_reference_material(name) {
            return Err(format!("{name} is HIEW distribution material").into());
        }
        if !binaries.contains(&name.as_str()) && std::str::from_utf8(bytes).is_err() {
            return Err(format!(
                "{name} is not text; only {} may be binary",
                binaries.join(" and ")
            )
            .into());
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

fn write_archive(writer: impl Write, format: Format, stem: &str, files: &Files) -> Result<()> {
    match format {
        Format::TarGz => write_tarball(writer, stem, files),
        Format::Zip => write_zip(writer, stem, files),
    }
}

fn write_tarball(writer: impl Write, stem: &str, files: &Files) -> Result<()> {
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

/// MS-DOS date 1980-01-01, the earliest ZIP timestamp, for reproducible entries.
const ZIP_DATE: u16 = (1 << 5) | 1;
/// Version 2.0 (deflate) created on Unix, so readers keep the stored file modes.
const ZIP_VERSION_MADE_BY: u16 = (3 << 8) | 20;
const ZIP_VERSION_NEEDED: u16 = 20;
/// General-purpose flag bit 11: names are UTF-8.
const ZIP_UTF8: u16 = 1 << 11;
const ZIP_DEFLATE: u16 = 8;

/// Write a deterministic ZIP archive: sorted entries, fixed timestamps, deflate.
fn write_zip(mut writer: impl Write, stem: &str, files: &Files) -> Result<()> {
    let mut central = Vec::new();
    let mut offset = 0_u32;
    for (name, bytes) in files {
        let path = format!("{stem}/{name}");
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes)?;
        let compressed = encoder.finish()?;
        let mut crc = Crc::new();
        crc.update(bytes);
        let fields = ZipFields {
            crc: crc.sum(),
            compressed: u32::try_from(compressed.len())?,
            size: u32::try_from(bytes.len())?,
            name: u16::try_from(path.len())?,
        };
        let mut local = Vec::with_capacity(30 + path.len());
        local.extend(0x0403_4b50_u32.to_le_bytes());
        local.extend(ZIP_VERSION_NEEDED.to_le_bytes());
        fields.write(&mut local);
        local.extend(0_u16.to_le_bytes()); // extra field length
        local.extend(path.as_bytes());
        writer.write_all(&local)?;
        writer.write_all(&compressed)?;

        central.extend(0x0201_4b50_u32.to_le_bytes());
        central.extend(ZIP_VERSION_MADE_BY.to_le_bytes());
        central.extend(ZIP_VERSION_NEEDED.to_le_bytes());
        fields.write(&mut central);
        central.extend([0; 8]); // extra, comment, disk start, internal attributes
        central.extend(((0o100_000 | mode(name)) << 16).to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend(path.as_bytes());
        offset = u32::try_from(local.len() + compressed.len())
            .ok()
            .and_then(|length| offset.checked_add(length))
            .ok_or("ZIP archive exceeds 4 GiB")?;
    }
    let entries = u16::try_from(files.len())?;
    let mut end = Vec::with_capacity(22);
    end.extend(0x0605_4b50_u32.to_le_bytes());
    end.extend([0; 4]); // this disk and the central directory's disk
    end.extend(entries.to_le_bytes());
    end.extend(entries.to_le_bytes());
    end.extend(u32::try_from(central.len())?.to_le_bytes());
    end.extend(offset.to_le_bytes());
    end.extend(0_u16.to_le_bytes()); // comment length
    writer.write_all(&central)?;
    writer.write_all(&end)?;
    Ok(())
}

struct ZipFields {
    crc: u32,
    compressed: u32,
    size: u32,
    name: u16,
}

impl ZipFields {
    /// The fields shared by local and central headers, from the flags onward.
    fn write(&self, out: &mut Vec<u8>) {
        out.extend(ZIP_UTF8.to_le_bytes());
        out.extend(ZIP_DEFLATE.to_le_bytes());
        out.extend(0_u16.to_le_bytes()); // time 00:00:00
        out.extend(ZIP_DATE.to_le_bytes());
        out.extend(self.crc.to_le_bytes());
        out.extend(self.compressed.to_le_bytes());
        out.extend(self.size.to_le_bytes());
        out.extend(self.name.to_le_bytes());
    }
}

/// The editor and any helper program are executable; everything else is text.
pub(crate) fn mode(name: &str) -> u32 {
    if matches!(name, "hiewbie" | "hiewbie-hem-portable-host") || name.ends_with(".exe") {
        0o755
    } else {
        0o644
    }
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
    hex(&Sha256::digest(bytes))
}

#[derive(Default)]
struct ArchiveHash {
    digest: Sha256,
    size: u64,
}

impl ArchiveHash {
    fn finish(self) -> (String, u64) {
        (hex(&self.digest.finalize()), self.size)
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

/// Archive bytes exactly as the packager writes them, for release fixtures.
#[cfg(test)]
pub(crate) fn archive_bytes(zip: bool, stem: &str, files: &Files) -> Vec<u8> {
    let format = if zip { Format::Zip } else { Format::TarGz };
    let mut bytes = Vec::new();
    write_archive(&mut bytes, format, stem, files).unwrap();
    bytes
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
        write_archive(&mut a, Format::TarGz, "hiewbie-fixture", &files).unwrap();
        write_archive(&mut b, Format::TarGz, "hiewbie-fixture", &files).unwrap();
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

    /// Read a ZIP archive's entries through its central directory.
    fn read_zip(archive: &[u8]) -> Vec<(String, u32, Vec<u8>)> {
        let end = archive.len() - 22;
        assert_eq!(archive[end..end + 4], 0x0605_4b50_u32.to_le_bytes());
        let field = |at: usize, width: usize| {
            archive[at..at + width]
                .iter()
                .rev()
                .fold(0_usize, |value, byte| (value << 8) | usize::from(*byte))
        };
        let count = field(end + 10, 2);
        let mut at = field(end + 16, 4);
        let mut result = Vec::new();
        for _ in 0..count {
            assert_eq!(field(at, 4), 0x0201_4b50);
            assert_eq!(field(at + 8, 2), usize::from(ZIP_UTF8));
            let (crc, compressed, size) = (field(at + 16, 4), field(at + 20, 4), field(at + 24, 4));
            let name_length = field(at + 28, 2);
            let mode = u32::try_from(field(at + 38, 4) >> 16).unwrap();
            let local = field(at + 42, 4);
            let name = String::from_utf8(archive[at + 46..at + 46 + name_length].to_vec()).unwrap();
            assert_eq!(field(local, 4), 0x0403_4b50);
            assert_eq!(
                archive[local + 30..local + 30 + name_length],
                *name.as_bytes()
            );
            let start = local + 30 + name_length;
            let mut bytes = Vec::new();
            flate2::read::DeflateDecoder::new(&archive[start..start + compressed])
                .read_to_end(&mut bytes)
                .unwrap();
            assert_eq!(bytes.len(), size);
            let mut check = Crc::new();
            check.update(&bytes);
            assert_eq!(usize::try_from(check.sum()).unwrap(), crc);
            result.push((name, mode, bytes));
            at += 46 + name_length;
        }
        result
    }

    #[test]
    fn zip_bytes_names_and_modes_are_deterministic() {
        let files = BTreeMap::from([
            ("hiewbie.exe".into(), b"MZ binary".to_vec()),
            ("notices/dependency/LICENSE".into(), b"license".to_vec()),
        ]);
        let mut a = Vec::new();
        let mut b = Vec::new();
        write_archive(&mut a, Format::Zip, "hiewbie-fixture", &files).unwrap();
        write_archive(&mut b, Format::Zip, "hiewbie-fixture", &files).unwrap();
        assert_eq!(a, b);
        assert_eq!(
            read_zip(&a),
            [
                (
                    "hiewbie-fixture/hiewbie.exe".into(),
                    0o100_755,
                    b"MZ binary".to_vec()
                ),
                (
                    "hiewbie-fixture/notices/dependency/LICENSE".into(),
                    0o100_644,
                    b"license".to_vec()
                ),
            ]
        );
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
        assert!(reject_unexpected_content(&files, &["hiewbie"]).is_ok());
        files.insert("notices/blob".into(), vec![0xff, 0xfe]);
        assert!(reject_unexpected_content(&files, &["hiewbie"]).is_err());
        files.remove("notices/blob");
        files.insert("hiewbie-hem-host.exe".into(), vec![0x4d, 0x5a, 0x90, 0xff]);
        assert!(reject_unexpected_content(&files, &["hiewbie"]).is_err());
        assert!(reject_unexpected_content(&files, &["hiewbie", "hiewbie-hem-host.exe"]).is_ok());
        files.insert("hiew32.ini".into(), b"[HiewIni]".to_vec());
        assert!(reject_unexpected_content(&files, &["hiewbie", "hiewbie-hem-host.exe"]).is_err());
        assert_eq!(mode("hiewbie-hem-host.exe"), 0o755);
        assert_eq!(mode("hiewbie-hem-portable-host"), 0o755);
        assert_eq!(mode("README.txt"), 0o644);
    }

    #[test]
    fn incomplete_evidence_cannot_qualify_the_archive() {
        assert!(require_state(EvidenceState::Built, false).is_err());
        assert!(require_state(EvidenceState::Inspected, false).is_ok());
        assert!(require_state(EvidenceState::Inspected, true).is_err());
        assert!(require_state(EvidenceState::RuntimeVerified, true).is_ok());
    }
}
