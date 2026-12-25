//! F9 and Save Copy As after losing both copies of one pending record.

use super::*;
use hiewbie::file::{SaveJob, SaveStart};
use hiewbie_core::SPILL_SIGNATURE;

const SIZE: usize = 2 * MAX_EDIT_BYTES;

fn original() -> Vec<u8> {
    vec![0x11; SIZE]
}

fn recovered() -> Vec<u8> {
    let mut model = original();
    model[128..128 + MAX_EDIT_BYTES].fill(0x33);
    model[SIZE - 5..].fill(0x44);
    for offset in [2, 5, 8, 11, 14] {
        model[offset] = 0x55;
    }
    model
}

fn flip_first(store: &FullDisk) {
    let mut guard = store.0.lock().unwrap();
    // The first move was one short record with two equal-size copies.
    let bytes = &mut guard.0;
    let second = bytes
        .windows(SPILL_SIGNATURE.len())
        .enumerate()
        .find(|(i, part)| *i > 0 && *part == SPILL_SIGNATURE)
        .unwrap()
        .0;
    for offset in [second - 1, 2 * second - 1] {
        bytes[offset] ^= 0x80;
    }
}

fn complete() -> Vec<u8> {
    let mut model = recovered();
    for (offset, byte) in model[..32].iter_mut().enumerate() {
        if ![2, 5, 8, 11, 14].contains(&offset) {
            *byte = 0x22;
        }
    }
    model
}

fn edited() -> (tempfile::TempDir, PathBuf, Ui<FileSource>, FullDisk) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pending.bin");
    std::fs::write(&path, original()).unwrap();
    let store = FullDisk(Arc::new(Mutex::new((Vec::new(), SIZE * 4))));
    let mut doc = Document::new(FileSource::open(&path).unwrap());
    doc.attach_spill(
        Box::new(store.clone()),
        SpillLimits {
            memory_entries: MAX_EDIT_BYTES,
            ..SpillLimits::default()
        },
    )
    .unwrap();
    doc.overwrite_bulk(FileOffset::new(0), &[0x22; 32]).unwrap();
    doc.overwrite_bulk(FileOffset::new(128), &vec![0x33; MAX_EDIT_BYTES])
        .unwrap();
    doc.overwrite_bulk(FileOffset::new(SIZE as u64 - 5), &[0x44; 5])
        .unwrap();
    doc.finish_bulk();
    for offset in [2, 5, 8, 11, 14] {
        doc.overwrite(FileOffset::new(offset), &[0x55]).unwrap();
    }
    let mut ui = Ui::new(Editor::new(doc, false), "pending.bin".into());
    ui.dispatch(Command::SetMode(ViewMode::Hex));
    ui.editor.begin_edit_with_pending().unwrap();
    (dir, path, ui, store)
}

fn damaged() -> (tempfile::TempDir, PathBuf, Ui<FileSource>, FullDisk) {
    let (dir, path, ui, store) = edited();
    flip_first(&store);
    (dir, path, ui, store)
}

pub(in crate::terminal::tests) fn review_fixture() -> hiewbie_core::SpillReview {
    static REVIEW: std::sync::OnceLock<hiewbie_core::SpillReview> = std::sync::OnceLock::new();
    REVIEW
        .get_or_init(|| {
            let (_dir, _path, ui, _store) = damaged();
            ui.editor.document().review_spill().unwrap().unwrap()
        })
        .clone()
}

fn refused(ui: &mut Ui<FileSource>, mut target: SaveDestination) {
    let mut started = target.prepare(ui.editor.document(), false);
    if let Err(SaveError::MetadataApprovalRequired(risk)) = started {
        target = SaveDestination::Acknowledged(risk);
        started = target.prepare(ui.editor.document(), false);
    }
    let Err(SaveError::SpillDamage(review)) = &started else {
        panic!("ordinary save must refuse the damaged record");
    };
    assert_eq!(review.ranges(), &[0..2, 3..5, 6..8, 9..11, 12..14, 15..32]);
    assert!(ui.complete_save_preparation(target, started).is_none());
}

fn approved(ui: &mut Ui<FileSource>, target: SaveDestination) -> SaveDestination {
    let copy = matches!(target, SaveDestination::Copy(_));
    refused(ui, target);
    let first = screen(ui, 80, 25);
    for span in [
        "Ranges 1-4 of 6",
        "00000000 - 00000001",
        "00000003 - 00000004",
        "00000006 - 00000007",
        "00000009 - 0000000A",
    ] {
        assert!(first.contains(span), "{first}");
    }
    assert_eq!(key(ui, KeyCode::Char('y')), UiAction::Continue);
    assert_eq!(key(ui, KeyCode::Right), UiAction::Continue);
    // No implicit confirmation from a second queued key before redraw.
    assert_eq!(key(ui, KeyCode::Char('y')), UiAction::Continue);
    let mut queued = std::collections::VecDeque::from([Event::Key(KeyEvent::new(
        KeyCode::Char('y'),
        KeyModifiers::NONE,
    ))]);
    assert!(ui.prepare_recovery_review(&mut Default::default(), &mut queued));
    assert!(queued.is_empty());
    let last = screen(ui, 54, 13);
    for span in [
        "Ranges 5-6 of 6",
        "0000000C - 0000000D",
        "0000000F - 0000001F",
        "(Y)es or (N)o ?",
    ] {
        assert!(last.contains(span), "{last}");
    }
    assert_eq!(last.contains("Save all other edits to a copy"), copy);
    assert_eq!(last.contains("Save all other edits to the file"), !copy);
    assert_eq!(key(ui, KeyCode::Enter), UiAction::Continue);
    assert_eq!(key(ui, KeyCode::F(9)), UiAction::Continue);
    assert_eq!(control(ui, KeyCode::Char('y')), UiAction::Continue);
    let UiAction::SaveIntact(destination) = key(ui, KeyCode::Char('Y')) else {
        panic!("expected confirmation on last page");
    };
    destination
}

fn stage(ui: &mut Ui<FileSource>, target: SaveDestination) -> SaveJob {
    let result = target.prepare(ui.editor.document(), false);
    let mut job = ui.complete_save_preparation(target, result).unwrap();
    while !job.is_staged() {
        job.step(ui.editor.document_mut()).unwrap();
    }
    job
}

#[test]
fn a_hidden_final_page_cannot_approve_a_partial_save() {
    let (_dir, path, mut ui, _store) = damaged();
    refused(&mut ui, SaveDestination::Original);
    assert!(screen(&mut ui, 80, 25).contains("Ranges 1-4 of 6"));
    assert_eq!(key(&mut ui, KeyCode::Right), UiAction::Continue);
    for (width, height) in [(1, 1), (80, 4), (22, 25), (53, 13), (54, 12)] {
        assert!(screen(&mut ui, 54, 13).contains("(Y)es or (N)o ?"));
        let hidden = screen(&mut ui, width, height);
        assert!(!hidden.contains("(Y)es or (N)o ?"));
        assert_eq!(key(&mut ui, KeyCode::Char('Y')), UiAction::Continue);
        assert!(ui.editor.document().is_dirty());
        assert_eq!(std::fs::read(&path).unwrap(), original());
    }
    key(&mut ui, KeyCode::Esc);
    assert!(ui.save_display.is_none());
}

#[test]
fn cancel_or_a_small_window_retains_every_pending_edit() {
    let (_dir, path, mut ui, store) = damaged();
    let revision = ui.editor.document().revision().unwrap();
    for cancel in [KeyCode::Esc, KeyCode::Char('n')] {
        assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
        refused(&mut ui, SaveDestination::Original);
        screen(&mut ui, 80, 25);
        key(&mut ui, KeyCode::Right);
        let small = screen(&mut ui, 48, 12);
        assert!(small.contains("Resize to 54x13"), "{small}");
        assert_eq!(key(&mut ui, KeyCode::Char('Y')), UiAction::Continue);
        assert!(ui.save_display.is_some());
        screen(&mut ui, 80, 25);
        key(&mut ui, KeyCode::Left);
        assert!(screen(&mut ui, 80, 25).contains("Ranges 1-4 of 6"));
        key(&mut ui, cancel);
        assert!(ui.save_display.is_none());
        assert!(revision.matches(ui.editor.document()));
        assert!(ui.editor.is_editing() && ui.editor.document().is_dirty());
        assert_eq!(std::fs::read(&path).unwrap(), original());
    }
    flip_first(&store);
    assert_eq!(logical(&mut ui), complete());
}

#[test]
fn only_replacing_the_original_retires_a_complete_draft_after_spill_damage() {
    use crate::terminal::tests::pending_tests::{records, review, visit};

    for replace in [false, true] {
        let (dir, path, mut ui, store) = edited();
        let copy = dir.path().join("copy.bin");
        ui.pending_journal = Some(pending::Session::new(
            path.with_file_name("pending"),
            ui.editor.document().source(),
        ));
        ui.update_pending();
        assert_eq!(records(&path).len(), 2);
        flip_first(&store);

        refused(&mut ui, SaveDestination::Original);
        assert!(screen(&mut ui, 80, 25).contains("Ranges 1-4 of 6"));
        key(&mut ui, KeyCode::Esc);
        ui.update_pending();
        assert_eq!(records(&path).len(), 2);
        assert_eq!(std::fs::read(&path).unwrap(), original());

        let target = if replace {
            SaveDestination::Original
        } else {
            SaveDestination::Copy(copy.clone())
        };
        let consent = approved(&mut ui, target);
        let result = stage(&mut ui, consent)
            .commit(ui.editor.document())
            .unwrap();
        ui.finish_save(Ok(result));
        ui.update_pending();
        drop(ui);
        drop(store);

        let (mut reopened, _) = visit(&path, false, true);
        if replace {
            assert!(records(&path).is_empty());
            assert!(reopened.save_display.is_none());
            assert_eq!(logical(&mut reopened), recovered());
            assert_eq!(std::fs::read(&path).unwrap(), recovered());
        } else {
            assert_eq!(std::fs::read(&copy).unwrap(), recovered());
            assert!(screen(&mut reopened, 80, 25).contains("An earlier edit of this file"));
            review(&mut reopened, KeyCode::Char('Y'));
            // The journal still includes all 27 bytes missing in the copy.
            assert_eq!(logical(&mut reopened), complete());
            control(&mut reopened, KeyCode::Char('z'));
            reopened.update_pending();
            assert_eq!(logical(&mut reopened), original());
            assert!(records(&path).is_empty());
            control(&mut reopened, KeyCode::Char('y'));
            reopened.update_pending();
            assert_eq!(logical(&mut reopened), complete());
            assert_eq!(std::fs::read(&path).unwrap(), original());
        }
    }
}

#[test]
fn confirmed_replacement_and_copy_write_exact_intact_bytes_only() {
    for copy in [false, true] {
        let (dir, path, mut ui, store) = damaged();
        let out = dir.path().join("copy.bin");
        let target = if copy {
            SaveDestination::Copy(out.clone())
        } else {
            assert_eq!(key(&mut ui, KeyCode::F(9)), UiAction::Save);
            SaveDestination::Original
        };
        let approved = approved(&mut ui, target);
        let job = stage(&mut ui, approved);
        assert_eq!(std::fs::read(&path).unwrap(), original());
        assert!(!out.exists());
        let result = job.commit(ui.editor.document()).unwrap();
        ui.finish_save(Ok(result));
        let result = if copy { &out } else { &path };
        assert_eq!(std::fs::read(result).unwrap(), recovered());
        assert_eq!(std::fs::metadata(result).unwrap().len(), SIZE as u64);
        assert_eq!(ui.editor.document().is_dirty(), copy);
        assert_eq!(ui.editor.is_editing(), copy);
        if copy {
            assert_eq!(std::fs::read(path).unwrap(), original());
        } else {
            assert_eq!(store.len(), 0);
            assert_eq!(logical(&mut ui), recovered());
        }
    }
}

#[test]
fn changed_damage_or_canceled_staging_cannot_publish_the_review() {
    let (_dir, path, mut ui, store) = damaged();
    let consent = approved(&mut ui, SaveDestination::Original);
    let Ok(SaveStart::Staging(mut job)) = consent.prepare(ui.editor.document(), false) else {
        panic!("approved save must stage");
    };
    job.step(ui.editor.document_mut()).unwrap();
    ui.cancel_save(&mut Some(job));
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert!(ui.editor.document().is_dirty());
    let consent = approved(&mut ui, SaveDestination::Original);
    let job = stage(&mut ui, consent);
    flip_first(&store);
    assert!(job.commit(ui.editor.document()).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original());
    assert!(ui.editor.document().is_dirty());
    flip_first(&store);
    let consent = approved(&mut ui, SaveDestination::Original);
    ui.editor
        .document_mut()
        .overwrite(FileOffset::new(100), &[0xff])
        .unwrap();
    assert!(consent.prepare(ui.editor.document(), false).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original());
}
