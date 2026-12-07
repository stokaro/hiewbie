//! Native versioned sidecars. Publication never opens the inspected file for writing.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use hiewbie_core::{Bookmarks, ByteSource, annotations::Annotations, encoding::EncodingId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{FileSource, open_regular, recovery::FileId};

const FORMAT: &str = "hiewbie-annotations";
const VERSION: u32 = 2;
const MAX_BYTES: usize = 1024 * 1024;
type DigestBytes = [u8; 32];

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    id: FileId,
    len: u64,
    sha256: DigestBytes,
}

impl Revision {
    pub fn capture(source: &FileSource, canceled: &dyn Fn() -> bool) -> io::Result<Self> {
        source.check_unchanged()?;
        let mut reader = open_regular(source.path())?;
        let id = FileId::read(&reader)?;
        if id != FileId::read(source.handle.as_file())? {
            return Err(invalid("the annotated source was replaced"));
        }
        let len = source.len();
        let mut remaining = len;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0; hiewbie_core::MAX_READ_BYTES];
        while remaining != 0 {
            if canceled() {
                return Err(io::Error::other("Annotation verification canceled"));
            }
            let count = buffer
                .len()
                .min(usize::try_from(remaining).unwrap_or(usize::MAX));
            reader.read_exact(&mut buffer[..count])?;
            hasher.update(&buffer[..count]);
            remaining -= count as u64;
        }
        source.check_unchanged()?;
        Ok(Self {
            id,
            len,
            sha256: hasher.finalize().into(),
        })
    }
}

/// Optional text view settings, independent from the sidecar's UTF-8 encoding.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TextProfile {
    pub mode: u8,
    pub odd: bool,
    pub code_page: u16,
    /// Stable native mapping identity, independent of picker/table ordering.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_native_encoding",
        deserialize_with = "deserialize_native_encoding"
    )]
    pub native_encoding: Option<EncodingId>,
}

impl TextProfile {
    fn valid(self) -> bool {
        self.mode <= 6 && self.code_page != 0
    }
}

fn serialize_native_encoding<S: serde::Serializer>(
    encoding: &Option<EncodingId>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    encoding.map(EncodingId::as_str).serialize(serializer)
}

fn deserialize_native_encoding<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<EncodingId>, D::Error> {
    Option::<String>::deserialize(deserializer)?
        .map(|name| {
            EncodingId::resolve(&name)
                .ok_or_else(|| serde::de::Error::custom("unknown native text encoding"))
        })
        .transpose()
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub annotations: Annotations,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bookmarks: Option<Bookmarks>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_profile: Option<TextProfile>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sidecar<T> {
    format: String,
    version: u32,
    source: Revision,
    metadata: T,
}

impl Sidecar<Metadata> {
    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let sidecar: Self = serde_json::from_slice(bytes).map_err(invalid)?;
        if sidecar.format != FORMAT || !matches!(sidecar.version, 1 | VERSION) {
            return Err(invalid("unsupported annotation sidecar format or version"));
        }
        if sidecar.version == 1
            && (sidecar.metadata.bookmarks.is_some() || sidecar.metadata.text_profile.is_some())
        {
            return Err(invalid("version 1 sidecars support annotations only"));
        }
        validate(&sidecar.metadata, sidecar.source.len)?;
        Ok(sidecar)
    }
}

fn validate(metadata: &Metadata, len: u64) -> io::Result<()> {
    if !metadata.annotations.validate()
        || metadata
            .bookmarks
            .as_ref()
            .is_some_and(|bookmarks| !bookmarks.validate(len))
        || metadata
            .text_profile
            .is_some_and(|profile| !profile.valid())
    {
        return Err(invalid("invalid annotation, bookmark, or encoding data"));
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct SidecarStamp(Option<DigestBytes>);

pub struct LoadedSidecar {
    pub metadata: Metadata,
    pub stamp: SidecarStamp,
    pub stale: bool,
}

pub fn load(source: &FileSource, canceled: &dyn Fn() -> bool) -> io::Result<Option<LoadedSidecar>> {
    let path = sidecar_path(source.path());
    let Some(bytes) = read_sidecar(&path, source)? else {
        return Ok(None);
    };
    let sidecar = Sidecar::decode(&bytes)?;
    let stale = sidecar.source != Revision::capture(source, canceled)?;
    Ok(Some(LoadedSidecar {
        metadata: sidecar.metadata,
        stamp: SidecarStamp(Some(Sha256::digest(&bytes).into())),
        stale,
    }))
}

pub struct Publication {
    pub stamp: SidecarStamp,
    /// Publication already happened if the directory sync failed.
    pub sync_error: Option<io::Error>,
}

pub fn save(
    source: &FileSource,
    expected: &SidecarStamp,
    revision: Revision,
    metadata: &Metadata,
) -> io::Result<Publication> {
    validate(metadata, revision.len)?;
    let sidecar = Sidecar {
        format: FORMAT.into(),
        version: VERSION,
        source: revision,
        metadata,
    };
    let bytes = serde_json::to_vec(&sidecar).map_err(invalid)?;
    if bytes.len() > MAX_BYTES {
        return Err(invalid("annotation sidecar exceeds 1 MiB"));
    }

    let path = sidecar_path(source.path());
    let parent = path
        .parent()
        .ok_or_else(|| invalid("sidecar has no parent directory"))?;
    let lock_path = with_suffix(&path, ".lock");
    let lock = open_lock(&lock_path)?;
    lock.try_lock()
        .map_err(|error| io::Error::other(format!("Cannot lock annotation sidecar: {error}")))?;
    let result = publish(source, &path, parent, expected, &bytes);
    let _ = lock.unlock();
    result
}

fn publish(
    source: &FileSource,
    path: &Path,
    parent: &Path,
    expected: &SidecarStamp,
    bytes: &[u8],
) -> io::Result<Publication> {
    let mut temporary = tempfile::Builder::new()
        .prefix(".hiewbie-annotations-")
        .tempfile_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;

    source.check_unchanged()?;
    let existing = read_sidecar(path, source)?;
    let actual = existing.as_ref().map(|bytes| Sha256::digest(bytes).into());
    if actual != expected.0 {
        return Err(io::Error::other(
            "Annotation sidecar changed in another session; reopen before saving",
        ));
    }
    if existing.is_some() {
        temporary.persist(path).map_err(|error| error.error)?;
    } else {
        temporary
            .persist_noclobber(path)
            .map_err(|error| error.error)?;
    }
    #[cfg(unix)]
    let sync_error = File::open(parent)
        .and_then(|directory| directory.sync_all())
        .err();
    #[cfg(not(unix))]
    let sync_error = None;
    Ok(Publication {
        stamp: SidecarStamp(Some(Sha256::digest(bytes).into())),
        sync_error,
    })
}

pub fn sidecar_path(source: &Path) -> PathBuf {
    with_suffix(source, ".hiewbie-meta.json")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

fn read_sidecar(path: &Path, source: &FileSource) -> io::Result<Option<Vec<u8>>> {
    if !regular_entry_exists(path)? {
        return Ok(None);
    }
    let file = open_regular(path)?;
    if FileId::read(&file)? == FileId::read(source.handle.as_file())? {
        return Err(invalid("the annotation sidecar aliases the source file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(invalid("annotation sidecar exceeds 1 MiB"));
    }
    Ok(Some(bytes))
}

fn open_lock(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    match options.clone().create_new(true).open(path) {
        Ok(file) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if !regular_entry_exists(path)? {
                return Err(error);
            }
            let file = options.open(path)?;
            if FileId::read(&file)? != FileId::read(&open_regular(path)?)? {
                return Err(invalid("annotation lock path changed"));
            }
            Ok(file)
        }
        Err(error) => Err(error),
    }
}

fn regular_entry_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(invalid(
            "annotation sidecars and locks require regular file entries",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};
    use hiewbie_core::{BookmarkCommand, BookmarkViewport, Command, Document, Editor, FileOffset};

    fn revision(source: &FileSource) -> Revision {
        Revision::capture(source, &|| false).unwrap()
    }

    fn metadata(source: FileSource, name: &str) -> Metadata {
        let mut editor = Editor::new(Document::new(source), true);
        editor.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
        editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new(name).unwrap(),
                id: None,
            })
            .unwrap();
        editor.set_bookmark_persistence(true);
        editor
            .dispatch(Command::Bookmark(BookmarkCommand::Store(
                BookmarkViewport::default(),
            )))
            .unwrap();
        Metadata {
            annotations: editor.annotations().clone(),
            bookmarks: editor.persistent_bookmarks().cloned(),
            text_profile: Some(TextProfile {
                mode: 3,
                odd: false,
                code_page: 1,
                native_encoding: None,
            }),
        }
    }

    #[test]
    fn text_profiles_accept_old_sidecars_and_persist_only_canonical_native_names() {
        let old = r#"{"mode":4,"odd":true,"code_page":866}"#;
        let legacy: TextProfile = serde_json::from_str(old).unwrap();
        assert_eq!(legacy.native_encoding, None);
        assert!(legacy.valid());
        assert_eq!(serde_json::to_string(&legacy).unwrap(), old);

        let native: TextProfile = serde_json::from_str(
            r#"{"mode":0,"odd":false,"code_page":1,"native_encoding":"CP-1251"}"#,
        )
        .unwrap();
        assert_eq!(
            native.native_encoding,
            hiewbie_core::encoding::resolve("windows-1251")
        );
        let stored = serde_json::to_value(native).unwrap();
        assert_eq!(stored["native_encoding"], "windows-1251");
        assert!(stored["native_encoding"].is_string());
        assert!(
            serde_json::from_str::<TextProfile>(
                r#"{"mode":0,"odd":false,"code_page":1,"native_encoding":"unknown-page"}"#
            )
            .is_err()
        );
    }

    #[test]
    fn native_text_profile_sidecar_round_trip_preserves_source_bytes_and_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native.bin");
        fs::write(&path, b"XYZ").unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let source = FileSource::open(&path).unwrap();
        let mut data = metadata(FileSource::open(&path).unwrap(), "Native view");
        data.text_profile = Some(TextProfile {
            mode: 0,
            odd: false,
            code_page: 1,
            native_encoding: Some(EncodingId::UTF32LE),
        });
        save(&source, &SidecarStamp::default(), revision(&source), &data).unwrap();
        let bytes = fs::read(sidecar_path(&path)).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            stored["metadata"]["text_profile"]["native_encoding"],
            "utf-32le"
        );
        assert_eq!(stored["metadata"]["text_profile"]["mode"], 0);
        let loaded = load(&source, &|| false).unwrap().unwrap();
        assert!(!loaded.stale);
        assert_eq!(loaded.metadata.text_profile, data.text_profile);
        assert_eq!(fs::read(&path).unwrap(), b"XYZ");
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    }

    #[test]
    fn sidecar_round_trip_preserves_bytes_and_mtime_and_detects_conflicting_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.bin");
        fs::write(&path, b"XYZ").unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let first = FileSource::open(&path).unwrap();
        let second = FileSource::open(&path).unwrap();
        assert!(load(&first, &|| false).unwrap().is_none());
        assert!(load(&second, &|| false).unwrap().is_none());

        let data = metadata(FileSource::open(&path).unwrap(), "Entry α");
        let first_save = save(&first, &SidecarStamp::default(), revision(&first), &data).unwrap();
        assert!(first_save.sync_error.is_none());
        let loaded = load(&second, &|| false).unwrap().unwrap();
        assert!(!loaded.stale);
        assert_eq!(loaded.metadata.annotations, data.annotations);
        assert_eq!(loaded.metadata.bookmarks, data.bookmarks);
        assert_eq!(loaded.metadata.text_profile, data.text_profile);
        let sidecar = sidecar_path(&path);
        let original = fs::read(&sidecar).unwrap();
        let competing = metadata(FileSource::open(&path).unwrap(), "Conflict");
        assert!(
            save(
                &second,
                &SidecarStamp::default(),
                revision(&second),
                &competing
            )
            .is_err()
        );
        assert_eq!(fs::read(&sidecar).unwrap(), original);
        save(&first, &first_save.stamp, revision(&first), &competing).unwrap();
        assert!(save(&second, &loaded.stamp, revision(&second), &data).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"XYZ");
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    }

    #[test]
    fn matching_rename_and_replacement_or_truncation_are_distinct() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.bin");
        let moved = dir.path().join("moved.bin");
        fs::write(&path, b"XYZ").unwrap();
        {
            let source = FileSource::open(&path).unwrap();
            save(
                &source,
                &SidecarStamp::default(),
                revision(&source),
                &Metadata::default(),
            )
            .unwrap();
        }
        fs::rename(&path, &moved).unwrap();
        fs::rename(sidecar_path(&path), sidecar_path(&moved)).unwrap();
        {
            let source = FileSource::open(&moved).unwrap();
            assert!(!load(&source, &|| false).unwrap().unwrap().stale);
        }
        let replacement = dir.path().join("replacement.bin");
        fs::write(&replacement, b"XYZ").unwrap();
        fs::rename(&moved, &path).unwrap();
        fs::rename(&replacement, &moved).unwrap();
        let source = FileSource::open(&moved).unwrap();
        assert!(load(&source, &|| false).unwrap().unwrap().stale);
        drop(source);
        fs::remove_file(&moved).unwrap();
        fs::rename(&path, &moved).unwrap();
        fs::write(&moved, b"XYZ!").unwrap();
        let source = FileSource::open(&moved).unwrap();
        assert!(load(&source, &|| false).unwrap().unwrap().stale);
        drop(source);
        fs::write(&moved, b"XY").unwrap();
        let source = FileSource::open(&moved).unwrap();
        assert!(load(&source, &|| false).unwrap().unwrap().stale);
        drop(source);
        fs::write(&moved, b"XYW").unwrap();
        assert!(
            load(&FileSource::open(&moved).unwrap(), &|| false)
                .unwrap()
                .unwrap()
                .stale
        );
    }

    #[test]
    fn v1_annotations_upgrade_and_wrong_or_oversized_sidecars_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.bin");
        fs::write(&path, b"XYZ").unwrap();
        let source = FileSource::open(&path).unwrap();
        let sidecar = sidecar_path(&path);
        let v1 = serde_json::json!({
            "format": FORMAT, "version": 1, "source": revision(&source),
            "metadata": {"annotations": [{
                "id": 7,
                "anchor": {"domain": "file", "address": 1, "offset": 1, "length": 1, "slice": null},
                "value": {"kind": "comment", "value": "diagnostic"}
            }]}
        });
        fs::write(&sidecar, serde_json::to_vec(&v1).unwrap()).unwrap();
        let v1 = load(&source, &|| false).unwrap().unwrap();
        assert!(!v1.stale);
        assert_eq!(v1.metadata.annotations.entries()[0].id, 7);
        save(&source, &v1.stamp, revision(&source), &v1.metadata).unwrap();
        let v2 = Sidecar::decode(&fs::read(&sidecar).unwrap()).unwrap();
        assert_eq!(v2.version, 2);
        assert_eq!(v2.metadata.annotations, v1.metadata.annotations);

        for invalid in [br#"{"version":99}"#.to_vec(), vec![b' '; MAX_BYTES + 1]] {
            fs::write(&sidecar, &invalid).unwrap();
            assert!(load(&source, &|| false).is_err());
            assert!(
                save(
                    &source,
                    &SidecarStamp::default(),
                    revision(&source),
                    &Metadata::default()
                )
                .is_err()
            );
            assert_eq!(fs::read(&sidecar).unwrap(), invalid);
            assert_eq!(fs::read(&path).unwrap(), b"XYZ");
        }
    }

    #[test]
    fn writer_lock_and_source_change_refuse_publication() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.bin");
        fs::write(&path, b"XYZ").unwrap();
        let source = FileSource::open(&path).unwrap();
        let sidecar = sidecar_path(&path);
        let lock = open_lock(&with_suffix(&sidecar, ".lock")).unwrap();
        lock.try_lock().unwrap();
        assert!(
            save(
                &source,
                &SidecarStamp::default(),
                revision(&source),
                &Metadata::default()
            )
            .is_err()
        );
        lock.unlock().unwrap();
        let captured = revision(&source);
        fs::write(&path, b"CHANGED!").unwrap();
        assert!(
            save(
                &source,
                &SidecarStamp::default(),
                captured,
                &Metadata::default()
            )
            .is_err()
        );
        assert!(!sidecar.exists());
    }
}
