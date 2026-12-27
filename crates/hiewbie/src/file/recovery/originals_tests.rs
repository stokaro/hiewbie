use super::*;
use crate::file::save_document;

fn at(value: u64) -> FileOffset {
    FileOffset::new(value)
}

/// A visit of the file with the setting on.
fn open(root: &Path) -> (Document<FileSource>, OriginalsStore) {
    let mut document = Document::new(FileSource::open(root.join("file.bin")).unwrap());
    let store = OriginalsStore::new(root.join("undo"), document.source());
    let originals = store.load(&mut document).unwrap();
    document.keep_saved_edits(Some(originals));
    (document, store)
}

fn save(document: &mut Document<FileSource>, store: &OriginalsStore) {
    let next = store.before_save(document).unwrap();
    let saved = save_document(document).unwrap();
    document.rebase(saved);
    document.keep_saved_edits(Some(next));
    store.after_save(document).unwrap();
}

fn kept(document: &Document<FileSource>) -> Vec<(u64, Vec<u8>)> {
    let edits = document.saved_edits().unwrap();
    edits
        .previous
        .ranges()
        .map(|(start, bytes)| (start.get(), bytes.to_vec()))
        .collect()
}

fn folder(bytes: &[u8]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("file.bin"), bytes).unwrap();
    root
}

#[test]
fn originals_return_after_a_restart() {
    let root = folder(b"abcdefgh");
    let (mut document, store) = open(root.path());
    assert!(!store.path().exists());
    document.overwrite(at(1), b"XY").unwrap();
    save(&mut document, &store);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(fs::metadata(store.path()).unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            fs::metadata(root.path().join("undo")).unwrap().mode() & 0o777,
            0o700
        );
    }

    let (mut document, store) = open(root.path());
    assert_eq!(kept(&document), [(1, b"bc".to_vec())]);
    document.insert(at(0), b"12").unwrap();
    save(&mut document, &store);
    let (mut document, store) = open(root.path());
    assert_eq!(kept(&document), [(3, b"bc".to_vec())]);
    document.restore_older_byte(at(3)).unwrap();
    document.restore_older_byte(at(4)).unwrap();
    save(&mut document, &store);
    assert_eq!(
        fs::read(root.path().join("file.bin")).unwrap(),
        b"12abcdefgh"
    );
    // The step was an edit too, and the bytes have their first values again.
    let (document, store) = open(root.path());
    assert_eq!(kept(&document), [(3, b"XY".to_vec())]);
    assert!(document.saved_edits().unwrap().first.is_empty());
    store.clear().unwrap();
    store.clear().unwrap();
    let left: Vec<_> = fs::read_dir(root.path().join("undo")).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(kept(&open(root.path()).0).is_empty());
}

#[test]
fn the_oldest_records_of_other_files_go_first() {
    let root = folder(b"abcdefgh");
    let (mut document, store) = open(root.path());
    document.overwrite(at(1), b"XY").unwrap();
    save(&mut document, &store);
    let undo = root.path().join("undo");
    let hour = std::time::Duration::from_secs(3600);
    let now = std::time::SystemTime::now();
    for (name, age) in [("old.undo", 3), ("new.undo", 1), ("notes.txt", 9)] {
        let file = fs::File::create(undo.join(name)).unwrap();
        file.set_len(1000).unwrap();
        file.set_modified(now - hour * age).unwrap();
    }
    let own = fs::metadata(store.path()).unwrap().len();
    store.trim(own + 2000);
    assert!(undo.join("old.undo").exists());
    store.trim(own + 1500);
    assert!(!undo.join("old.undo").exists());
    assert!(undo.join("new.undo").exists());
    // The record of the open file and other files of the folder stay.
    store.trim(0);
    assert!(!undo.join("new.undo").exists());
    assert!(store.path().exists() && undo.join("notes.txt").exists());
}

#[test]
fn a_file_that_another_program_changed_has_no_originals() {
    let root = folder(b"abcdefgh");
    let file = root.path().join("file.bin");
    let (mut document, store) = open(root.path());
    document.overwrite(at(1), b"XY").unwrap();
    save(&mut document, &store);
    drop(document);
    for (bytes, count) in [
        // Another byte changed, the saved ones are in their places.
        (&b"aXYdefg!"[..], 1),
        (b"aXbdefgh", 0),
        (b"aXYdefghi", 0),
        (b"aX", 0),
        (b"aXYdefgh", 1),
    ] {
        fs::write(&file, bytes).unwrap();
        let (document, _) = open(root.path());
        assert_eq!(kept(&document).len(), count, "{bytes:?}");
    }
}

#[test]
fn an_interrupted_save_keeps_the_originals_of_both_states() {
    let root = folder(b"abcdefgh");
    let (mut document, store) = open(root.path());
    document.overwrite(at(1), b"X").unwrap();
    save(&mut document, &store);
    document.overwrite(at(5), b"Y").unwrap();
    let _next = store.before_save(&mut document).unwrap();
    // The process ends before the file changes.
    let (document, _) = open(root.path());
    assert_eq!(kept(&document), [(1, b"b".to_vec())]);
    // The process ends behind the change.
    fs::write(root.path().join("file.bin"), b"aXcdeYgh").unwrap();
    let (document, _) = open(root.path());
    assert_eq!(kept(&document), [(1, b"b".to_vec()), (5, b"f".to_vec())]);
}

#[test]
fn a_damaged_record_is_refused_and_replaced() {
    let root = folder(b"abcdefgh");
    let (mut document, store) = open(root.path());
    document.overwrite(at(1), b"XY").unwrap();
    save(&mut document, &store);
    let good = fs::read(store.path()).unwrap();
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 1;
        fs::write(store.path(), &bad).unwrap();
        let error = store.load(&mut document).unwrap_err();
        assert_eq!(error.to_string(), DAMAGED, "{at}");
    }
    fs::write(store.path(), &good[..good.len() - 1]).unwrap();
    assert!(store.load(&mut document).is_err());
    // A record of another path has a good checksum and is still refused.
    let mut other = OriginalsStore::new(root.path().join("undo"), document.source());
    other.key = "0".repeat(64);
    fs::write(store.path(), &good).unwrap();
    assert!(other.load(&mut document).is_err());

    fs::write(store.path(), b"").unwrap();
    document.keep_saved_edits(Some(SavedEdits::default()));
    document.overwrite(at(4), b"Z").unwrap();
    save(&mut document, &store);
    let (document, _) = open(root.path());
    assert_eq!(kept(&document), [(4, b"e".to_vec())]);
}

#[cfg(unix)]
#[test]
fn a_record_that_others_can_read_or_a_link_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let root = folder(b"abcdefgh");
    let (mut document, store) = open(root.path());
    document.overwrite(at(1), b"XY").unwrap();
    save(&mut document, &store);
    fs::set_permissions(store.path(), fs::Permissions::from_mode(0o644)).unwrap();
    assert!(store.load(&mut document).is_err());
    fs::set_permissions(store.path(), fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        store.load(&mut document).unwrap().previous.ranges().count(),
        1
    );
    let elsewhere = root.path().join("elsewhere");
    fs::rename(store.path(), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, store.path()).unwrap();
    assert!(store.load(&mut document).is_err());
}
