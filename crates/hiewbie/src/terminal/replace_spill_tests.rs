//! A Ctrl+F3 run past the memory bound of pending edits (FK-52, ADR 0017).
//! Replacements past the bound move to a private file, and the original file
//! is written once, when the run ends.

use super::*;
use hiewbie::file::{SaveError, SpillFile};
use hiewbie_core::{MAX_EDIT_BYTES, MAX_PENDING_BYTES, SearchRequest, SpillLimits, SpillStore};
use std::io;
use std::sync::{Arc, Mutex};

#[path = "salvage_tests.rs"]
pub(super) mod salvage;

/// Records of a 4,000-byte pattern and a 96-byte gap. Replacing all 384
/// patterns changes 1,536,000 bytes, half again the 1 MiB bound.
const RECORD: usize = 4096;
const PATTERN: usize = 4000;
const RECORDS: usize = 384;
/// The replacements that fit in memory before the run needs the store.
const IN_MEMORY: u64 = (MAX_PENDING_BYTES / PATTERN) as u64;

fn pattern() -> Vec<u8> {
    (0..PATTERN).map(|index| (index % 251) as u8).collect()
}

/// Every byte differs from the pattern, so each replacement adds 4,000
/// pending bytes.
fn replacement() -> Vec<u8> {
    pattern().iter().map(|byte| byte ^ 0x80).collect()
}

fn source() -> Vec<u8> {
    let mut bytes = Vec::with_capacity(RECORD * RECORDS);
    for _ in 0..RECORDS {
        bytes.extend_from_slice(&pattern());
        bytes.extend_from_slice(&[0xFF; RECORD - PATTERN]);
    }
    bytes
}

/// The file after the first `replaced` patterns were replaced.
fn expected(replaced: u64) -> Vec<u8> {
    let mut bytes = source();
    for record in 0..replaced as usize {
        let start = record * RECORD;
        bytes[start..start + PATTERN].copy_from_slice(&replacement());
    }
    bytes
}

/// A writable file view whose store lives in `state/spill`, as the session
/// attaches it ([`FileSession::configure_spill`]), but under the test's directory.
fn spill_view() -> (tempfile::TempDir, PathBuf, Ui<FileSource>) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.bin");
    std::fs::write(&path, source()).unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    let store = SpillFile::new(directory.path().join("state").join("spill"));
    document
        .attach_spill(Box::new(store), SpillLimits::default())
        .unwrap();
    let mut app = Ui::new(Editor::new(document, false), "records.bin".into());
    app.dispatch(Command::SetMode(ViewMode::Hex));
    (directory, path, app)
}

/// Start the run with the pattern and replacement and answer A at the first
/// match.
fn start_all(app: &mut Ui<FileSource>) {
    app.start_replace_run(SearchRequest::bytes(pattern()).unwrap(), replacement());
    drive(app, |_| false);
    assert_eq!(total(app), Some(replace_run::Prompt::Ask));
    key(app, KeyCode::Char('a'));
}

/// Run the scan until it ends or `stop` holds. Returns the largest count of
/// pending entries in memory seen on the way.
fn drive(app: &mut Ui<FileSource>, mut stop: impl FnMut(&Ui<FileSource>) -> bool) -> usize {
    let mut largest = 0;
    for _ in 0..1_000_000 {
        largest = largest.max(app.editor.document().pending_memory_entries());
        if !app.editor.is_searching() || stop(app) {
            return largest;
        }
        app.advance_search();
    }
    panic!("the run did not settle");
}

fn total(app: &Ui<FileSource>) -> Option<replace_run::Prompt> {
    match app.dialog {
        Some(Dialog::ReplaceRun(prompt)) => Some(prompt),
        _ => None,
    }
}

/// Complete the save the run asked for, as the session does.
fn save(app: &mut Ui<FileSource>) {
    let saved = hiewbie::file::save_document(app.editor.document_mut()).unwrap();
    app.finish_save(Ok(hiewbie::file::SaveCommit::Replacement(saved)));
}

fn logical(app: &mut Ui<FileSource>) -> Vec<u8> {
    let len = app.editor.document().len() as usize;
    let mut bytes = vec![0; len];
    let mut done = 0;
    while done < bytes.len() {
        let count = app
            .editor
            .document_mut()
            .read_at(
                FileOffset::new(done as u64),
                &mut bytes[done..(done + hiewbie_core::MAX_READ_BYTES).min(len)],
            )
            .unwrap();
        assert!(count > 0);
        done += count;
    }
    bytes
}

/// A replaces every match past the old 1 MiB stop. Memory holds at most the
/// bound, the file stays untouched during the run, and one save writes all
/// 384 replacements.
#[test]
fn fk52_run_past_the_memory_bound_writes_every_replacement_once() {
    let (_directory, path, mut app) = spill_view();
    start_all(&mut app);
    let largest = drive(&mut app, |_| false);
    assert_eq!(
        total(&app),
        Some(replace_run::Prompt::Total(RECORDS as u64))
    );
    assert!(largest <= MAX_PENDING_BYTES, "{largest} entries in memory");
    let document = app.editor.document();
    assert!(document.has_spilled_edits());
    assert!(document.pending_memory_entries() <= MAX_PENDING_BYTES);
    assert!(document.spill_usage().1 > 0);
    assert!(app.editor.is_editing());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        source(),
        "no write before the end"
    );

    assert_eq!(app.take_replace_save(), Some(UiAction::Save));
    save(&mut app);
    assert_eq!(app.take_replace_save(), None);
    assert_eq!(std::fs::read(&path).unwrap(), expected(RECORDS as u64));
    assert!(!app.editor.is_editing());
    assert!(!app.editor.document().is_dirty());
    assert!(!app.editor.document().has_spilled_edits());
    assert_eq!(app.editor.document().spill_usage(), (0, 0));
    assert!(screen(&mut app, 80, 25).contains("Total replaces: 384"));
}

/// Esc during the scan after the bound stops the run and writes the
/// replacements so far, on disk and in memory alike.
#[test]
fn fk52_escape_past_the_memory_bound_writes_the_replacements_so_far() {
    let (_directory, path, mut app) = spill_view();
    start_all(&mut app);
    drive(&mut app, |app| {
        app.editor.document().spill_usage().0 > 0
            && app.editor.document().pending_memory_entries() > 0
    });
    assert!(app.editor.is_searching());
    key(&mut app, KeyCode::Esc);
    let Some(replace_run::Prompt::Aborted { replaced }) = total(&app) else {
        panic!("expected the abort window, got {:?}", total(&app));
    };
    assert!(
        replaced > IN_MEMORY && replaced < RECORDS as u64,
        "{replaced}"
    );
    assert_eq!(logical(&mut app), expected(replaced));
    assert_eq!(std::fs::read(&path).unwrap(), source());

    assert_eq!(app.take_replace_save(), Some(UiAction::Save));
    save(&mut app);
    assert_eq!(std::fs::read(&path).unwrap(), expected(replaced));
    assert!(!app.editor.document().is_dirty());
    assert_eq!(app.editor.document().spill_usage(), (0, 0));
}

/// A store that cannot be created stops the run at the bound as Esc does.
/// The replacements before it stay in memory and are written.
#[test]
fn fk52_failed_store_stops_the_run_and_writes_the_replacements_before_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.bin");
    std::fs::write(&path, source()).unwrap();
    // A file where the store's directory should be.
    let blocked = directory.path().join("spill");
    std::fs::write(&blocked, b"").unwrap();
    let mut document = Document::new(FileSource::open(&path).unwrap());
    document
        .attach_spill(Box::new(SpillFile::new(blocked)), SpillLimits::default())
        .unwrap();
    let mut app = Ui::new(Editor::new(document, false), "records.bin".into());
    app.dispatch(Command::SetMode(ViewMode::Hex));

    start_all(&mut app);
    drive(&mut app, |_| false);
    assert_eq!(
        total(&app),
        Some(replace_run::Prompt::Aborted {
            replaced: IN_MEMORY
        })
    );
    assert_eq!(
        app.message,
        "Replacement stopped: byte source: the spill directory is not a directory"
    );
    assert!(!app.editor.document().has_spilled_edits());
    assert_eq!(std::fs::read(&path).unwrap(), source());

    assert_eq!(app.take_replace_save(), Some(UiAction::Save));
    save(&mut app);
    assert_eq!(std::fs::read(&path).unwrap(), expected(IN_MEMORY));
}

/// A successful save of the partial result must not hide why All stopped.
/// The user needs the actual configured number in an 80-column terminal.
#[test]
fn fk52_limit_and_count_remain_visible_after_saving_the_prefix() {
    for (bytes, segments, field, limit) in [
        (3 * MAX_EDIT_BYTES, 32, "spill.bytes", 3 * MAX_EDIT_BYTES),
        (4 << 20, 1, "spill.segments", 1),
    ] {
        let (directory, path, mut app) = spill_view();
        let store = SpillFile::new(directory.path().join("state").join("spill"));
        let limits = SpillLimits {
            memory_entries: MAX_EDIT_BYTES,
            bytes,
            segments,
        };
        app.editor
            .document_mut()
            .attach_spill(Box::new(store), limits)
            .unwrap();
        start_all(&mut app);
        drive(&mut app, |_| false);
        let notice = format!("Replacement stopped: {field} limit {limit}");
        let before = screen(&mut app, 80, 25);
        assert!(before.contains("Aborted by hacker"));
        assert!(before.contains(&notice), "before save: {notice}");
        assert_eq!(std::fs::read(&path).unwrap(), source());
        assert_eq!(app.take_replace_save(), Some(UiAction::Save));
        save(&mut app);
        let after = screen(&mut app, 80, 25);
        assert!(after.contains("Aborted by hacker"));
        assert!(after.contains(&notice), "after save: {notice}");
        assert_eq!(std::fs::read(&path).unwrap(), expected(32));
        key(&mut app, KeyCode::Esc);
        let result = screen(&mut app, 80, 25);
        assert!(result.contains("Total replaces: 32"));
        assert!(!result.contains(&notice));
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
    }
}

/// A failed save at the end of a run past the bound keeps every replacement
/// pending in edit mode. F9 writes them; Esc discards them and the store.
#[test]
fn fk52_failed_save_after_the_bound_keeps_the_run_for_f9_or_esc() {
    for retry in [true, false] {
        let (_directory, path, mut app) = spill_view();
        start_all(&mut app);
        drive(&mut app, |_| false);
        assert_eq!(app.take_replace_save(), Some(UiAction::Save));
        app.finish_save(Err(SaveError::Io(std::io::Error::other("injected"))));
        assert_eq!(app.message, "Save failed; pending edits retained: injected");
        assert!(app.editor.is_editing());
        assert!(app.editor.document().has_spilled_edits());
        assert_eq!(std::fs::read(&path).unwrap(), source());
        assert_eq!(logical(&mut app), expected(RECORDS as u64));

        // While the save is pending the whole run is one command.
        key(&mut app, KeyCode::Esc);
        assert!(app.dialog.is_none());
        control(&mut app, KeyCode::Char('z'));
        assert!(!app.editor.document().is_dirty());
        assert_eq!(logical(&mut app), source());
        assert!(!app.editor.document_mut().undo().unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), source());
        control(&mut app, KeyCode::Char('y'));
        assert_eq!(logical(&mut app), expected(RECORDS as u64));
        assert!(app.editor.document().has_spilled_edits());
        assert_eq!(std::fs::read(&path).unwrap(), source());
        if retry {
            assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::Save);
            save(&mut app);
            assert_eq!(std::fs::read(&path).unwrap(), expected(RECORDS as u64));
        } else {
            key(&mut app, KeyCode::Esc);
            assert_eq!(logical(&mut app), source());
            assert_eq!(std::fs::read(&path).unwrap(), source());
        }
        assert!(!app.editor.is_editing());
        assert!(!app.editor.document().is_dirty());
        assert_eq!(app.editor.document().spill_usage(), (0, 0));
        assert!(!app.editor.document_mut().undo().unwrap());
        assert!(!app.editor.document_mut().redo().unwrap());
    }
}

#[test]
fn insert_and_truncate_after_failed_run_preserve_the_replacements_and_undo_order() {
    let (_directory, path, mut app) = spill_view();
    start_all(&mut app);
    drive(&mut app, |_| false);
    assert_eq!(app.take_replace_save(), Some(UiAction::Save));
    app.finish_save(Err(SaveError::Io(std::io::Error::other("injected"))));
    key(&mut app, KeyCode::Esc);
    control(&mut app, KeyCode::Home);
    assert_eq!(app.editor.cursor(), FileOffset::new(0));
    let replaced = expected(RECORDS as u64);
    let mut shifted = replaced.clone();
    shifted.insert(0, b'X');
    control(&mut app, KeyCode::Char('b'));
    key(&mut app, KeyCode::Char('5'));
    key(&mut app, KeyCode::Char('8'));
    assert_eq!(app.editor.document().len(), shifted.len() as u64);
    assert_eq!(logical(&mut app), shifted);
    control(&mut app, KeyCode::Char('z'));
    assert_eq!(logical(&mut app), replaced);
    control(&mut app, KeyCode::Char('y'));
    assert_eq!(logical(&mut app), shifted);
    assert_eq!(app.editor.cursor(), FileOffset::new(1));
    key(&mut app, KeyCode::F(10));
    key(&mut app, KeyCode::Char('y'));
    assert_eq!(logical(&mut app), b"X");
    control(&mut app, KeyCode::Char('z'));
    assert_eq!(logical(&mut app), shifted);
    assert_eq!(std::fs::read(&path).unwrap(), source());
    assert_eq!(key(&mut app, KeyCode::F(9)), UiAction::Save);
    save(&mut app);
    assert_eq!(std::fs::read(&path).unwrap(), shifted);
    assert_eq!(app.editor.document().spill_usage(), (0, 0));
}

/// A store in memory with `room` bytes. An append past it writes what fits
/// and fails as a full file system does.
#[derive(Clone, Debug)]
struct FullDisk(Arc<Mutex<(Vec<u8>, usize)>>);

impl SpillStore for FullDisk {
    fn len(&self) -> u64 {
        self.0.lock().unwrap().0.len() as u64
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.0.lock().unwrap();
        let (stored, room) = &mut *state;
        let fits = room.saturating_sub(stored.len()).min(bytes.len());
        stored.extend_from_slice(&bytes[..fits]);
        if fits < bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                "no space left on device",
            ));
        }
        Ok(())
    }

    fn read_exact_at(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let state = self.0.lock().unwrap();
        let start = usize::try_from(offset).unwrap();
        let bytes = state
            .0
            .get(start..start + out.len())
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        out.copy_from_slice(bytes);
        Ok(())
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        self.0.lock().unwrap().0.truncate(len as usize);
        Ok(())
    }
}

/// A full disk partway through a later move to disk stops the run as Esc
/// does. The store keeps the earlier moves only, every replacement so far
/// stays pending, the file is untouched until the save, and the save writes
/// exactly those replacements.
#[test]
fn fk52_full_disk_stops_the_run_and_keeps_every_replacement_so_far() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("records.bin");
    std::fs::write(&path, source()).unwrap();
    let store = FullDisk(Arc::new(Mutex::new((Vec::new(), 600 * 1024))));
    let mut document = Document::new(FileSource::open(&path).unwrap());
    // A small memory tier moves to disk every 16 replacements, so several
    // moves succeed before the disk is full.
    let limits = SpillLimits {
        memory_entries: MAX_EDIT_BYTES,
        ..SpillLimits::default()
    };
    document
        .attach_spill(Box::new(store.clone()), limits)
        .unwrap();
    let mut app = Ui::new(Editor::new(document, false), "records.bin".into());
    app.dispatch(Command::SetMode(ViewMode::Hex));

    start_all(&mut app);
    let mut before = 0;
    drive(&mut app, |_| {
        before = store.len();
        false
    });
    let Some(replace_run::Prompt::Aborted { replaced }) = total(&app) else {
        panic!("expected the abort window, got {:?}", total(&app));
    };
    assert!(replaced > 16 && replaced < RECORDS as u64, "{replaced}");
    assert_eq!(
        app.message,
        "Replacement stopped: byte source: no space left on device"
    );
    assert!(before > 0);
    assert_eq!(store.len(), before, "the failed move left nothing behind");
    assert!(app.editor.document().has_spilled_edits());
    assert_eq!(logical(&mut app), expected(replaced));
    assert_eq!(std::fs::read(&path).unwrap(), source());

    assert_eq!(app.take_replace_save(), Some(UiAction::Save));
    save(&mut app);
    assert_eq!(std::fs::read(&path).unwrap(), expected(replaced));
    assert!(!app.editor.document().is_dirty());
    assert_eq!(store.len(), 0);
    assert!(screen(&mut app, 80, 25).contains("no space left on device"));
}
