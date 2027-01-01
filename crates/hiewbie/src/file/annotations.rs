//! Native versioned sidecars. Publication never opens the inspected file for writing.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

use hiewbie_core::ByteSource;
use hiewbie_core::annotations::sidecar::{
    FileIdentity, MAX_SIDECAR_BYTES, Sidecar, SourceRevision,
};
pub use hiewbie_core::annotations::sidecar::{Metadata, NamesFile, TextProfile};
use sha2::{Digest, Sha256};

use super::{FileSource, open_regular, recovery::FileId};

type DigestBytes = [u8; 32];

pub struct Revision(SourceRevision);

impl Revision {
    pub fn capture(source: &FileSource, canceled: &dyn Fn() -> bool) -> io::Result<Self> {
        let sha256 = Self::hash(source, canceled, &|_, _| {})?;
        Ok(Self(SourceRevision {
            id: Some(FileId::read(source.regular()?.handle.as_file())?.into()),
            len: source.len(),
            sha256,
        }))
    }

    /// The SHA-256 of the complete saved file. `change` can put other bytes into a part
    /// before it counts, and gets its offset.
    pub(super) fn hash(
        source: &FileSource,
        canceled: &dyn Fn() -> bool,
        change: &dyn Fn(u64, &mut [u8]),
    ) -> io::Result<DigestBytes> {
        if source.is_member() {
            return Err(invalid(
                "an archive member has no place for a sidecar; save a copy of it first",
            ));
        }
        source.check_unchanged()?;
        let mut reader = open_regular(source.path())?;
        if FileId::read(&reader)? != FileId::read(source.regular()?.handle.as_file())? {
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
            change(len - remaining, &mut buffer[..count]);
            hasher.update(&buffer[..count]);
            remaining -= count as u64;
        }
        source.check_unchanged()?;
        Ok(hasher.finalize().into())
    }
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
    let Some(Stored { bytes, volume }) = read_sidecar(&path, source)? else {
        return Ok(None);
    };
    let sidecar = Sidecar::decode(&bytes)?;
    let stale = !sidecar
        .source
        .matches_native(Revision::capture(source, canceled)?.0, volume);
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
    let bytes = Sidecar::encode(revision.0, metadata)?;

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
    let actual = existing
        .as_ref()
        .map(|stored| Sha256::digest(&stored.bytes).into());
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

/// The path of a Names file as the sidecar of `document` stores it, or `None`
/// for `<file>.names`, which F10 and F11 propose anyway, and for a path that
/// a sidecar cannot hold.
pub fn names_file(document: &Path, names: &Path) -> Option<NamesFile> {
    let document = std::path::absolute(document).ok()?;
    let names = std::path::absolute(names).ok()?;
    if names == document.with_extension("names") {
        return None;
    }
    let stored = match names.strip_prefix(document.parent()?) {
        Ok(inside) => {
            let parts: Option<Vec<_>> = inside
                .components()
                .map(|part| match part {
                    Component::Normal(part) => part.to_str(),
                    _ => None,
                })
                .collect();
            NamesFile::Relative(parts?.join("/"))
        }
        Err(_) => NamesFile::Absolute(names.to_str()?.to_owned()),
    };
    stored.is_valid().then_some(stored)
}

/// The Names file that a sidecar of `document` stores. `None` when this
/// system reads the stored path differently, such as a Windows drive on Unix.
pub fn names_path(document: &Path, names: &NamesFile) -> Option<PathBuf> {
    match names {
        NamesFile::Relative(inside) => {
            let mut path = std::path::absolute(document).ok()?.parent()?.to_owned();
            for part in inside.split('/') {
                let part = Path::new(part);
                part.components()
                    .all(|part| matches!(part, Component::Normal(_)))
                    .then(|| path.push(part))?;
            }
            Some(path)
        }
        NamesFile::Absolute(path) => Path::new(path).is_absolute().then(|| path.into()),
    }
}

pub fn sidecar_path(source: &Path) -> PathBuf {
    with_suffix(source, ".hiewbie-meta.json")
}

pub(super) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

/// A sidecar's bytes and the volume that holds it now.
struct Stored {
    bytes: Vec<u8>,
    /// The source is compared on this volume, since the sidecar is beside it.
    volume: u64,
}

fn read_sidecar(path: &Path, source: &FileSource) -> io::Result<Option<Stored>> {
    if !regular_entry_exists(path)? {
        return Ok(None);
    }
    let file = open_regular(path)?;
    let id = FileId::read(&file)?;
    if id == FileId::read(source.regular()?.handle.as_file())? {
        return Err(invalid("the annotation sidecar aliases the source file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_SIDECAR_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SIDECAR_BYTES {
        return Err(invalid("annotation sidecar exceeds 8 MiB"));
    }
    Ok(Some(Stored {
        bytes,
        volume: FileIdentity::from(id).volume,
    }))
}

pub(super) fn open_lock(path: &Path) -> io::Result<File> {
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

pub(super) fn regular_entry_exists(path: &Path) -> io::Result<bool> {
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
    use hiewbie_core::annotations::{
        AnnotationDomain, AnnotationText, MarkColor, SavedColor, TextAnnotation,
    };
    use hiewbie_core::encoding::EncodingId;
    use hiewbie_core::{BookmarkCommand, BookmarkViewport, Command, Document, Editor, FileOffset};

    mod volume;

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
            names_file: None,
        }
    }

    #[test]
    fn a_names_file_path_is_relative_inside_the_folder_and_absolute_outside() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("проект");
        let document = folder.join("app.exe");
        let relative = |path: &str| Some(NamesFile::Relative(path.into()));
        for (names, stored) in [
            (folder.join("app-2.names"), relative("app-2.names")),
            (
                folder.join("имена").join("общие.names"),
                relative("имена/общие.names"),
            ),
            (
                dir.path().join("общие.names"),
                Some(NamesFile::Absolute(
                    dir.path().join("общие.names").to_str().unwrap().into(),
                )),
            ),
            // F10 and F11 propose this one anyway.
            (folder.join("app.names"), None),
            (folder.join("app.txt"), None),
            (folder.join(".names").join("x"), None),
        ] {
            assert_eq!(names_file(&document, &names), stored, "{names:?}");
            if let Some(stored) = stored {
                assert_eq!(names_path(&document, &stored), Some(names));
            }
        }
        // The folder can move with its files.
        let moved = dir.path().join("копия").join("app.exe");
        assert_eq!(
            names_path(&moved, &relative("имена/общие.names").unwrap()),
            Some(dir.path().join("копия").join("имена").join("общие.names"))
        );
        // A path of another system is not proposed.
        let foreign = if cfg!(windows) {
            "/srv/x.names"
        } else {
            r"C:\work\x.names"
        };
        assert_eq!(
            names_path(&document, &NamesFile::Absolute(foreign.into())),
            None
        );
        #[cfg(windows)]
        assert_eq!(names_path(&document, &relative("C:x.names").unwrap()), None);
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
            "format": "hiewbie-annotations", "version": 1, "source": revision(&source).0,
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
        let bytes = fs::read(&sidecar).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["version"],
            2
        );
        let v2 = Sidecar::decode(&bytes).unwrap();
        assert_eq!(v2.metadata.annotations, v1.metadata.annotations);

        for invalid in [
            br#"{"version":99}"#.to_vec(),
            vec![b' '; MAX_SIDECAR_BYTES + 1],
        ] {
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
    fn attribute_colors_save_as_version_4_and_named_colors_return_to_version_2() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("colors.bin");
        fs::write(&path, b"0123456789").unwrap();
        let source = FileSource::open(&path).unwrap();
        let sidecar = sidecar_path(&path);
        let mut editor = Editor::new(Document::new(FileSource::open(&path).unwrap()), true);
        editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
        editor
            .dispatch(Command::SetAnnotationColor(SavedColor::Attribute(0x4F)))
            .unwrap();
        let mut data = Metadata {
            annotations: editor.annotations().clone(),
            ..Metadata::default()
        };
        let version = |bytes: &[u8]| {
            serde_json::from_slice::<serde_json::Value>(bytes).unwrap()["version"].clone()
        };

        save(&source, &SidecarStamp::default(), revision(&source), &data).unwrap();
        assert_eq!(version(&fs::read(&sidecar).unwrap()), 4);
        let loaded = load(&source, &|| false).unwrap().unwrap();
        assert!(!loaded.stale);
        assert_eq!(loaded.metadata.annotations, data.annotations);

        // Recoloring with a named color writes the version older hiewbie reads.
        editor
            .dispatch(Command::SetAnnotationColor(MarkColor::Green.into()))
            .unwrap();
        data.annotations = editor.annotations().clone();
        save(&source, &loaded.stamp, revision(&source), &data).unwrap();
        assert_eq!(version(&fs::read(&sidecar).unwrap()), 2);
        assert_eq!(fs::read(&path).unwrap(), b"0123456789");
    }

    #[test]
    fn portable_metadata_binds_to_exact_content_then_saves_with_native_identity() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("input.bin");
        fs::write(&path, b"XYZ").unwrap();
        let source = FileSource::open(&path).unwrap();
        let sidecar = sidecar_path(&path);
        let mut portable = revision(&source).0;
        portable.id = None;
        let mut metadata = metadata(FileSource::open(&path).unwrap(), "Browser entry");
        metadata.text_profile.as_mut().unwrap().native_encoding = Some(EncodingId::UTF32LE);
        fs::write(&sidecar, Sidecar::encode(portable, &metadata).unwrap()).unwrap();

        let loaded = load(&source, &|| false).unwrap().unwrap();
        assert!(!loaded.stale);
        assert_eq!(loaded.metadata.annotations, metadata.annotations);
        assert_eq!(loaded.metadata.bookmarks, metadata.bookmarks);
        assert_eq!(loaded.metadata.text_profile, metadata.text_profile);
        save(&source, &loaded.stamp, revision(&source), &loaded.metadata).unwrap();
        let native = Sidecar::decode(&fs::read(&sidecar).unwrap()).unwrap();
        assert_eq!(native.source.id, revision(&source).0.id);
        assert_eq!(native.metadata.annotations, metadata.annotations);
        assert_eq!(native.metadata.text_profile, metadata.text_profile);
        assert_eq!(fs::read(&path).unwrap(), b"XYZ");

        portable.sha256 = Sha256::digest(b"XYW").into();
        fs::write(&sidecar, Sidecar::encode(portable, &metadata).unwrap()).unwrap();
        assert!(load(&source, &|| false).unwrap().unwrap().stale);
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
