//! A restart can give the volume that holds a file and its sidecar another
//! device number. These tests write the number that a real sidecar recorded
//! as another one, which is what a renumbered disk looks like to its reader.

use super::*;

/// Edits the stored sidecar as JSON, as an older or renumbered file would be.
fn rewrite(sidecar: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut file: serde_json::Value = serde_json::from_slice(&fs::read(sidecar).unwrap()).unwrap();
    edit(&mut file);
    fs::write(sidecar, serde_json::to_vec(&file).unwrap()).unwrap();
}

fn recorded(sidecar: &Path) -> FileIdentity {
    Sidecar::decode(&fs::read(sidecar).unwrap())
        .unwrap()
        .source
        .id
        .unwrap()
}

fn current(source: &FileSource) -> FileIdentity {
    revision(source).0.id.unwrap()
}

fn stale(source: &FileSource) -> bool {
    load(source, &|| false).unwrap().unwrap().stale
}

/// Metadata that each version holding the file ID can store.
fn versions(path: &Path) -> [(u32, Metadata); 3] {
    let named = metadata(FileSource::open(path).unwrap(), "Entry");
    let annotations = Metadata {
        annotations: named.annotations.clone(),
        ..Metadata::default()
    };
    let mut editor = Editor::new(Document::new(FileSource::open(path).unwrap()), true);
    editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
    editor
        .dispatch(Command::SetAnnotationColor(SavedColor::Attribute(0x4F)))
        .unwrap();
    let attribute = Metadata {
        annotations: editor.annotations().clone(),
        ..Metadata::default()
    };
    [(1, annotations), (2, named), (4, attribute)]
}

#[test]
fn a_renumbered_volume_keeps_the_marks_of_every_native_version() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("input.bin");
    fs::write(&path, b"0123456789").unwrap();
    let sidecar = sidecar_path(&path);
    for (version, data) in versions(&path) {
        if sidecar.exists() {
            fs::remove_file(&sidecar).unwrap();
        }
        let source = FileSource::open(&path).unwrap();
        save(&source, &SidecarStamp::default(), revision(&source), &data).unwrap();
        let actual = current(&source);
        rewrite(&sidecar, |file| {
            file["version"] = version.into();
            file["source"]["id"]["volume"] = (actual.volume ^ 0x5A).into();
        });
        assert_eq!(
            recorded(&sidecar),
            FileIdentity {
                volume: actual.volume ^ 0x5A,
                index: actual.index,
            }
        );

        let loaded = load(&source, &|| false).unwrap().unwrap();
        assert!(!loaded.stale, "version {version}");
        assert_eq!(loaded.metadata.annotations, data.annotations);
        assert_eq!(loaded.metadata.bookmarks, data.bookmarks);
        assert_eq!(loaded.metadata.text_profile, data.text_profile);

        // The next save records the number that the volume has now.
        save(&source, &loaded.stamp, revision(&source), &loaded.metadata).unwrap();
        assert_eq!(recorded(&sidecar), actual, "version {version}");
        assert!(!stale(&source));
        assert_eq!(fs::read(&path).unwrap(), b"0123456789");
    }
}

#[test]
fn a_renumbered_sidecar_matches_neither_another_file_nor_another_volume() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("input.bin");
    let original = directory.path().join("original.bin");
    fs::write(&path, b"XYZ").unwrap();
    let sidecar = sidecar_path(&path);
    let actual = {
        let source = FileSource::open(&path).unwrap();
        let data = metadata(FileSource::open(&path).unwrap(), "Entry");
        save(&source, &SidecarStamp::default(), revision(&source), &data).unwrap();
        current(&source)
    };
    let renumbered = actual.volume ^ 0x5A;
    rewrite(&sidecar, |file| {
        file["source"]["id"]["volume"] = renumbered.into();
    });
    let stored = Sidecar::decode(&fs::read(&sidecar).unwrap())
        .unwrap()
        .source;

    // The same bytes and index on a volume other than the sidecar's are not
    // taken for the recorded file, whatever number the sidecar's volume has.
    {
        let source = FileSource::open(&path).unwrap();
        let now = revision(&source).0;
        assert!(stored.matches_native(now, actual.volume));
        assert!(!stored.matches_native(now, renumbered));
        assert!(!stored.matches_native(now, actual.volume ^ 0xA5));
        assert!(!stale(&source));
    }

    // A copy with the same bytes at the same path is another file.
    fs::rename(&path, &original).unwrap();
    fs::copy(&original, &path).unwrap();
    {
        let copy = FileSource::open(&path).unwrap();
        assert_ne!(current(&copy).index, actual.index);
        assert!(stale(&copy));
    }
    fs::remove_file(&path).unwrap();
    fs::rename(&original, &path).unwrap();
    assert!(!stale(&FileSource::open(&path).unwrap()));
    assert_eq!(fs::read(&path).unwrap(), b"XYZ");
}

/// `/dev/shm` is a tmpfs on Linux, another volume than the temporary
/// directory. A file reached through a link there is not on its sidecar's
/// volume, so only the exact recorded identity matches it.
#[cfg(target_os = "linux")]
#[test]
fn a_file_linked_from_another_volume_matches_only_exactly() {
    use std::os::unix::fs::{MetadataExt, symlink};

    let directory = tempfile::tempdir().unwrap();
    let elsewhere = match tempfile::tempdir_in("/dev/shm") {
        Ok(elsewhere) => elsewhere,
        Err(error) => {
            eprintln!("skipped: no directory in /dev/shm: {error}");
            return;
        }
    };
    let target = elsewhere.path().join("target.bin");
    fs::write(&target, b"XYZ").unwrap();
    let link = directory.path().join("link.bin");
    symlink(&target, &link).unwrap();
    let sidecar = sidecar_path(&link);
    let source = FileSource::open(&link).unwrap();
    let data = metadata(FileSource::open(&link).unwrap(), "Linked");
    save(&source, &SidecarStamp::default(), revision(&source), &data).unwrap();
    let actual = current(&source);
    let sidecar_volume = fs::metadata(&sidecar).unwrap().dev();
    if actual.volume == sidecar_volume {
        eprintln!("skipped: /dev/shm is on the temporary directory's volume");
        return;
    }
    assert!(!stale(&source));

    // The linked file's volume was renumbered. Nothing beside the sidecar
    // relates the old number to the new one.
    rewrite(&sidecar, |file| {
        file["source"]["id"]["volume"] = (actual.volume ^ 0x5A).into();
    });
    assert!(stale(&source));
    // The sidecar's own volume with the linked file's index.
    rewrite(&sidecar, |file| {
        file["source"]["id"]["volume"] = sidecar_volume.into();
    });
    assert!(stale(&source));
    assert_eq!(fs::read(&target).unwrap(), b"XYZ");
}
