use super::*;
use crate::file::{
    save_document,
    spill::{shift_spilled_edits, shifted_expected, spill_edits, spill_expected, spill_source},
};
use hiewbie_core::{FileOffset, MAX_READ_BYTES, SpillLimits};
use std::{
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn opened(root: &Path) -> (Editor<FileSource>, PendingJournal) {
    let source = FileSource::open(root.join("source.bin")).unwrap();
    let mut doc = Document::new(source);
    doc.attach_spill(
        Box::new(SpillFile::new(root.join("spill"))),
        SpillLimits::default(),
    )
    .unwrap();
    let journal = PendingJournal::new(root.join("spill"), doc.source());
    (Editor::new(doc, false), journal)
}

fn logical(editor: &mut Editor<FileSource>) -> Vec<u8> {
    let doc = editor.document_mut();
    let mut result = vec![0; doc.len() as usize];
    for (i, chunk) in result.chunks_mut(MAX_READ_BYTES).enumerate() {
        assert_eq!(
            doc.read_at(FileOffset::new((i * MAX_READ_BYTES) as u64), chunk)
                .unwrap(),
            chunk.len()
        );
    }
    result
}

#[test]
fn edit_child() {
    let Some(path) = std::env::var_os("HIEWBIE_TEST_PENDING_DIRECTORY") else {
        return;
    };
    let root = Path::new(&path);
    let source = FileSource::open(root.join("source.bin")).unwrap();
    let mut doc = Document::new(source);
    let mut journal = PendingJournal::new(root.join("spill"), doc.source());
    assert_eq!(journal.inspect(doc.source()).unwrap(), None);
    let kind = std::env::var("HIEWBIE_TEST_PENDING_KIND").unwrap();
    if kind == "memory" {
        doc.overwrite(FileOffset::new(2), b"xyz").unwrap();
        assert!(!doc.has_spilled_edits());
    } else {
        spill_edits(&mut doc, root.join("spill"));
        if kind == "shifted" {
            shift_spilled_edits(&mut doc);
        }
        assert!(doc.has_spilled_edits());
    }
    journal.record(&doc).unwrap();
    doc.overwrite(FileOffset::new(0), b"END").unwrap();
    journal.record(&doc).unwrap();
    assert!(
        journal
            .active
            .as_ref()
            .is_some_and(|active| active.header.committed > active.header.base)
    );
    fs::write(root.join("ready"), b"").unwrap();
    thread::sleep(Duration::from_secs(60));
}

struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_process_killed_before_save_offers_exact_memory_spill_and_shifted_bytes() {
    for kind in ["memory", "spilled", "shifted"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("source.bin");
        let original = spill_source();
        fs::write(&path, &original).unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let mut expected = match kind {
            "memory" => {
                let mut bytes = original.clone();
                bytes[2..5].copy_from_slice(b"xyz");
                bytes
            }
            "spilled" => spill_expected(),
            _ => shifted_expected(),
        };
        expected[..3].copy_from_slice(b"END");
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--nocapture",
                "--exact",
                "file::recovery::pending::tests::edit_child",
            ])
            .env("HIEWBIE_TEST_PENDING_DIRECTORY", root)
            .env("HIEWBIE_TEST_PENDING_KIND", kind)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut guard = Guard(child);
        let deadline = Instant::now() + Duration::from_secs(30);
        while !root.join("ready").exists() {
            assert!(guard.0.try_wait().unwrap().is_none(), "{kind}");
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let (mut editor, mut journal) = opened(root);
        assert_eq!(
            journal
                .inspect(editor.document().source())
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        guard.0.kill().unwrap();
        assert!(!guard.0.wait().unwrap().success());
        assert_eq!(
            journal.inspect(editor.document().source()).unwrap(),
            Some(expected.len() as u64)
        );
        assert_eq!(logical(&mut editor), original);
        assert!(!editor.is_editing());
        journal.restore(&mut editor).unwrap();
        assert!(editor.is_editing());
        assert_eq!(logical(&mut editor), expected);
        editor.dispatch(hiewbie_core::Command::Undo).unwrap();
        assert_eq!(logical(&mut editor), original);
        editor.dispatch(hiewbie_core::Command::Redo).unwrap();
        assert_eq!(logical(&mut editor), expected);
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
        editor
            .document_mut()
            .overwrite(FileOffset::new(4), b"!")
            .unwrap();
        expected[4] = b'!';
        journal.record(editor.document()).unwrap();
        let new_source = save_document(editor.document_mut()).unwrap();
        editor.complete_save(new_source);
        journal.record(editor.document()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(fs::metadata(&path).unwrap().len(), expected.len() as u64);
        assert_eq!(fs::read_dir(root.join("spill")).unwrap().count(), 0);
        let (editor, mut journal) = opened(root);
        assert_eq!(journal.inspect(editor.document().source()).unwrap(), None);
    }
}

fn stored(root: &Path) -> (PathBuf, PathBuf) {
    fs::write(root.join("source.bin"), b"ABCD").unwrap();
    let (mut editor, mut journal) = opened(root);
    journal.record(editor.document()).unwrap();
    assert!(!root.join("spill").exists());
    editor
        .document_mut()
        .overwrite(FileOffset::new(0), b"X")
        .unwrap();
    journal.record(editor.document()).unwrap();
    let body = journal
        .body_path(&journal.active.as_ref().unwrap().header)
        .unwrap();
    (journal.path.clone(), body)
}

#[test]
fn refuse_a_damaged_manifest_or_body_and_a_different_source_revision() {
    for fault in [
        "manifest",
        "data",
        "truncated",
        "source",
        "replaced",
        "link",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (head, body) = stored(root);
        let path = root.join("source.bin");
        match fault {
            "manifest" => fs::write(&head, b"wrong").unwrap(),
            "data" => {
                let mut bytes = fs::read(&body).unwrap();
                *bytes.last_mut().unwrap() ^= 0x40;
                fs::write(&body, bytes).unwrap();
            }
            "truncated" => fs::write(&body, b"").unwrap(),
            "replaced" => {
                fs::rename(&path, root.join("previous.bin")).unwrap();
                fs::write(&path, b"ABCD").unwrap();
            }
            "source" => fs::write(&path, b"another").unwrap(),
            _ => fs::hard_link(&body, root.join("other")).unwrap(),
        }
        let (editor, mut journal) = opened(root);
        let error = journal
            .inspect(editor.document().source())
            .unwrap_err()
            .to_string();
        if matches!(fault, "source" | "replaced") {
            assert_eq!(error, FOREIGN);
        } else {
            assert_eq!(error, DAMAGED, "{fault}");
        }
        assert!(head.exists() && body.exists());
        assert!(!editor.document().is_dirty());
    }
}

#[test]
fn a_partial_append_uses_only_the_committed_prefix_and_a_changed_body_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (head, body) = stored(root);
    fs::OpenOptions::new()
        .append(true)
        .open(&body)
        .unwrap()
        .write_all(b"short")
        .unwrap();
    let (mut editor, mut journal) = opened(root);
    assert_eq!(
        journal.inspect(editor.document().source()).unwrap(),
        Some(4)
    );
    journal.restore(&mut editor).unwrap();
    assert_eq!(logical(&mut editor), b"XBCD");
    drop(journal);
    let (mut editor, mut journal) = opened(root);
    assert_eq!(
        journal.inspect(editor.document().source()).unwrap(),
        Some(4)
    );
    fs::write(&body, b"").unwrap();
    assert!(journal.restore(&mut editor).is_err());
    assert!(journal.clear().is_err());
    assert!(head.exists());
    assert_eq!(logical(&mut editor), b"ABCD");
    assert!(!editor.is_editing());
}

// A Unix lock is advisory. Another writer can change the held inode in place.
#[cfg(unix)]
#[test]
fn damage_after_the_offer_never_restores_or_deletes_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (head, body) = stored(root);
    let (mut editor, mut journal) = opened(root);
    assert_eq!(
        journal.inspect(editor.document().source()).unwrap(),
        Some(4)
    );
    let mut other = journal.active.as_ref().unwrap().header.clone();
    other.target_len = 8;
    let data = serde_json::to_vec(&other).unwrap();
    fs::write(&head, [Sha256::digest(&data).as_slice(), &data].concat()).unwrap();
    assert_eq!(
        journal.restore(&mut editor).unwrap_err().to_string(),
        CHANGED
    );
    assert!(journal.clear().is_err());
    drop(journal);
    let (mut editor, mut journal) = opened(root);
    assert_eq!(
        journal.inspect(editor.document().source()).unwrap(),
        Some(8)
    );
    assert!(journal.restore(&mut editor).is_err());
    assert!(!editor.is_editing());
    assert_eq!(logical(&mut editor), b"ABCD");
    fs::write(&head, b"broken").unwrap();
    assert!(journal.clear().is_err());
    assert!(head.exists() && body.exists());
}

#[test]
fn a_full_disk_at_publication_preserves_the_prior_commit_and_all_live_edits() {
    use crate::file::save_faults::{Fault, with_fault};
    for append in [false, true] {
        for retry in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let source = root.join("source.bin");
            fs::write(&source, b"ABCD").unwrap();
            let (mut editor, mut journal) = opened(root);
            editor
                .document_mut()
                .overwrite(FileOffset::new(0), b"X")
                .unwrap();
            journal.record(editor.document()).unwrap();
            let expected: &[u8] = if append {
                editor
                    .document_mut()
                    .overwrite(FileOffset::new(1), b"Y")
                    .unwrap();
                b"XYCD"
            } else {
                editor
                    .document_mut()
                    .insert(FileOffset::new(1), b"Y")
                    .unwrap();
                b"XYBCD"
            };
            let error = with_fault(Fault::PendingPublish, || journal.record(editor.document()))
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::StorageFull);
            assert_eq!(logical(&mut editor), expected);
            assert_eq!(fs::read(&source).unwrap(), b"ABCD");
            if retry {
                journal.record(editor.document()).unwrap();
            }
            drop(journal);
            drop(editor);
            let expected = if retry { expected } else { b"XBCD" };
            let (mut editor, mut journal) = opened(root);
            assert_eq!(
                journal.inspect(editor.document().source()).unwrap(),
                Some(expected.len() as u64)
            );
            assert!(journal.record(editor.document()).is_err());
            journal.restore(&mut editor).unwrap();
            assert!(journal.discard_offered(editor.document().source()).is_err());
            assert_eq!(logical(&mut editor), expected);
            assert_eq!(fs::read(&source).unwrap(), b"ABCD");
            let body = journal
                .body_path(&journal.active.as_ref().unwrap().header)
                .unwrap();
            journal.clear().unwrap();
            assert!(!journal.path.try_exists().unwrap());
            assert!(!body.try_exists().unwrap());
            // A recovered insertion uses a delete-on-close snapshot on Windows.
            // Clearing the journal must leave that live edit readable.
            assert_eq!(logical(&mut editor), expected);
            editor.dispatch(hiewbie_core::Command::DiscardEdit).unwrap();
            assert_eq!(logical(&mut editor), b"ABCD");
            assert_eq!(fs::read(&source).unwrap(), b"ABCD");
            assert_eq!(fs::read_dir(root.join("spill")).unwrap().count(), 0);
        }
    }
}

#[test]
fn a_file_replaced_after_review_cannot_authorize_restore_or_discard() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (head, body) = stored(root);
    let (mut editor, mut journal) = opened(root);
    assert_eq!(
        journal.inspect(editor.document().source()).unwrap(),
        Some(4)
    );
    let source = root.join("source.bin");
    fs::rename(&source, root.join("moved.bin")).unwrap();
    fs::write(&source, b"ABCD").unwrap();
    assert!(journal.restore(&mut editor).is_err());
    assert!(journal.discard_offered(editor.document().source()).is_err());
    assert!(head.exists() && body.exists());
    assert!(!editor.is_editing());
    assert_eq!(fs::read(&source).unwrap(), b"ABCD");
}
