//! The file with the patch groups, beside the file that they change.
//!
//! It is bound to the contents of the file with every group off, so a copy of both
//! files works, and a save with other groups on does not break the binding.

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use hiewbie_core::ByteSource as _;
use hiewbie_core::patch::{GroupBase, MAX_GROUP_FILE_BYTES, PatchGroups};
use sha2::{Digest, Sha256};

use super::annotations::{Revision, open_lock, regular_entry_exists, with_suffix};
use super::{FileSource, open_regular};

/// The groups file that this session read or wrote, to notice another session.
#[derive(Debug, Default)]
pub struct Stamp(Option<[u8; 32]>);

pub struct Loaded {
    pub groups: PatchGroups,
    pub stamp: Stamp,
    /// The opened file is the one that the groups were made for.
    pub matches: bool,
}

pub fn path(source: &Path) -> PathBuf {
    with_suffix(source, ".hiewbie-groups.json")
}

/// The length and the hash of the saved file with every group off.
fn base(
    source: &FileSource,
    groups: &PatchGroups,
    canceled: &dyn Fn() -> bool,
) -> io::Result<GroupBase> {
    let sha256 = Revision::hash(source, canceled, &|offset, part| {
        groups.cover_with_base(offset, part);
    })?;
    Ok(GroupBase {
        length: source.len(),
        sha256,
    })
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    if !regular_entry_exists(path)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    open_regular(path)?
        .take(MAX_GROUP_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

pub fn load(source: &FileSource, canceled: &dyn Fn() -> bool) -> io::Result<Option<Loaded>> {
    let Some(bytes) = read(&path(source.path()))? else {
        return Ok(None);
    };
    let (groups, stored) = PatchGroups::decode(&bytes).map_err(io::Error::other)?;
    let matches = stored.length == source.len() && stored == base(source, &groups, canceled)?;
    Ok(Some(Loaded {
        groups,
        stamp: Stamp(Some(Sha256::digest(&bytes).into())),
        matches,
    }))
}

/// Replace the groups file as a whole. Without groups the file goes away.
pub fn save(
    source: &FileSource,
    expected: &Stamp,
    groups: &PatchGroups,
    canceled: &dyn Fn() -> bool,
) -> io::Result<Stamp> {
    let bytes = if groups.groups().is_empty() {
        None
    } else {
        let base = base(source, groups, canceled)?;
        Some(groups.encode(base).map_err(io::Error::other)?)
    };
    let path = path(source.path());
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let lock = open_lock(&with_suffix(&path, ".lock"))?;
    lock.try_lock()
        .map_err(|error| io::Error::other(format!("cannot lock the groups file: {error}")))?;
    let result = publish(&path, parent, expected, bytes.as_deref());
    let _ = lock.unlock();
    result
}

fn publish(
    path: &Path,
    parent: &Path,
    expected: &Stamp,
    bytes: Option<&[u8]>,
) -> io::Result<Stamp> {
    let existing = read(path)?.map(|bytes| <[u8; 32]>::from(Sha256::digest(&bytes)));
    if existing != expected.0 {
        return Err(io::Error::other(
            "another session changed the groups file; open the file again",
        ));
    }
    let Some(bytes) = bytes else {
        if existing.is_some() {
            fs::remove_file(path)?;
        }
        return Ok(Stamp(None));
    };
    let mut temporary = tempfile::Builder::new()
        .prefix(".hiewbie-groups-")
        .tempfile_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    if existing.is_some() {
        temporary.persist(path).map_err(|error| error.error)?;
    } else {
        temporary
            .persist_noclobber(path)
            .map_err(|error| error.error)?;
    }
    Ok(Stamp(Some(Sha256::digest(bytes).into())))
}

#[cfg(test)]
mod tests {
    use hiewbie_core::{Command, Document, Editor, FileOffset};

    use super::*;

    const NEVER: &dyn Fn() -> bool = &|| false;

    fn group(path: &Path) -> PatchGroups {
        let source = FileSource::open(path).unwrap();
        let mut editor = Editor::new(Document::new(source), false);
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .document_mut()
            .overwrite(FileOffset::new(1), b"X")
            .unwrap();
        let mut groups = PatchGroups::default();
        let changes = groups.ungrouped(editor.document_mut()).unwrap();
        groups.add("one", changes).unwrap();
        groups
    }

    #[test]
    fn groups_come_back_for_the_same_contents_only() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.bin");
        fs::write(&file, b"0123").unwrap();
        let groups = group(&file);
        let source = FileSource::open(&file).unwrap();
        assert!(load(&source, NEVER).unwrap().is_none());
        let stamp = save(&source, &Stamp::default(), &groups, NEVER).unwrap();
        let loaded = load(&source, NEVER).unwrap().unwrap();
        assert!(loaded.matches);
        assert_eq!(loaded.groups, groups);
        assert_eq!(loaded.stamp.0, stamp.0);
        // The file itself stays as it is.
        assert_eq!(fs::read(&file).unwrap(), b"0123");

        for (bytes, matches) in [
            // With the group on, another byte, longer, shorter.
            (&b"0X23"[..], true),
            (b"0X2-", false),
            (b"01234", false),
            (b"01", false),
        ] {
            fs::write(&file, bytes).unwrap();
            let source = FileSource::open(&file).unwrap();
            let loaded = load(&source, NEVER).unwrap().unwrap();
            assert_eq!(loaded.matches, matches, "{bytes:?}");
            assert_eq!(loaded.groups, groups);
        }

        // A copy of both files works too.
        let copy = folder.path().join("b.bin");
        fs::write(&copy, b"0123").unwrap();
        fs::copy(path(&file), path(&copy)).unwrap();
        let source = FileSource::open(&copy).unwrap();
        assert!(load(&source, NEVER).unwrap().unwrap().matches);
    }

    #[test]
    fn a_change_in_another_session_or_a_damaged_file_is_not_overwritten() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.bin");
        fs::write(&file, b"0123").unwrap();
        let groups = group(&file);
        let source = FileSource::open(&file).unwrap();
        let stamp = save(&source, &Stamp::default(), &groups, NEVER).unwrap();
        // This session has read nothing, so it cannot know what it would replace.
        assert!(save(&source, &Stamp::default(), &groups, NEVER).is_err());

        let stored = fs::read(path(&file)).unwrap();
        fs::write(path(&file), &stored[..stored.len() - 9]).unwrap();
        assert!(load(&source, NEVER).is_err());
        assert!(save(&source, &stamp, &groups, NEVER).is_err());
        assert_eq!(fs::read(path(&file)).unwrap(), &stored[..stored.len() - 9]);

        // Stopped before the end, and with no temporary file left.
        fs::write(path(&file), &stored).unwrap();
        assert!(save(&source, &stamp, &groups, &|| true).is_err());
        assert_eq!(fs::read(path(&file)).unwrap(), stored);
        let names = || {
            let mut names: Vec<_> = fs::read_dir(folder.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        let lock = "a.bin.hiewbie-groups.json.lock";
        assert_eq!(names(), ["a.bin", "a.bin.hiewbie-groups.json", lock]);

        // Without groups there is no file.
        let stamp = save(&source, &stamp, &PatchGroups::default(), NEVER).unwrap();
        assert_eq!(names(), ["a.bin", lock]);
        save(&source, &stamp, &groups, NEVER).unwrap();
        assert_eq!(fs::read(path(&file)).unwrap(), stored);
    }
}
