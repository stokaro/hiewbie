//! A new document must recover exact logical bytes without saving its source.

use super::*;
use crate::{BlockFillProgress, BlockPattern, Command, Editor, ViewMode};

#[derive(Debug)]
struct Image(Vec<u8>);

impl EditSnapshot for Image {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read_exact_at(&self, offset: FileOffset, out: &mut [u8]) -> io::Result<()> {
        assert!(out.len() <= MAX_READ_BYTES);
        let start = usize::try_from(offset.get()).unwrap();
        out.copy_from_slice(
            self.0
                .get(start..start + out.len())
                .ok_or(io::ErrorKind::UnexpectedEof)?,
        );
        Ok(())
    }
}

fn capture(doc: &Document<MemorySource>) -> Vec<u8> {
    let mut image = Vec::new();
    doc.write_pending(&mut image).unwrap();
    image
}

fn replay(original: &[u8], image: Vec<u8>, base: usize, expected: &[u8]) {
    let (mut second, _) = spilling(original.to_vec());
    second
        .restore_pending(Arc::new(Image(image)), base as u64, expected.len() as u64)
        .unwrap();
    assert!(second.is_dirty());
    assert_eq!(second.len(), expected.len() as u64);
    assert_eq!(read_all(&mut second), expected);
    assert_eq!(second.source().as_slice(), original);
    assert!(second.undo().unwrap());
    assert!(!second.is_dirty());
    assert_eq!(read_all(&mut second), original);
    assert!(!second.undo().unwrap());
    assert!(second.redo().unwrap());
    assert_eq!(read_all(&mut second), expected);
    second.discard();
    assert_eq!(read_all(&mut second), original);
}

#[test]
fn the_journal_streams_both_tiers_and_applies_overlapping_incremental_writes_in_order() {
    let original = vec![0x11; MEMORY * 4];
    let (mut doc, _) = spilling(original.clone());
    doc.overwrite_bulk(at(4), &vec![0x22; MEMORY]).unwrap();
    let mut image = capture(&doc);
    let mut base = image.len();
    replay(&original, image.clone(), base, &read_all(&mut doc));
    for (offset, value, len) in [
        (MEMORY * 2, 0x33, MEMORY),
        (1, 0x55, 7),
        (4, 0x11, 3),
        (MEMORY * 2 - 1, 0x44, 9),
    ] {
        let before = doc.revision().unwrap();
        doc.overwrite_bulk(at(offset), &vec![value; len]).unwrap();
        if let Some(delta) = doc.pending_delta(&before) {
            assert_eq!(delta.len(), 12 + len * 2);
            image.extend_from_slice(&delta);
        } else {
            image = capture(&doc);
            base = image.len();
        }
        replay(&original, image.clone(), base, &read_all(&mut doc));
    }
    doc.finish_bulk();
    let before = doc.revision().unwrap();
    doc.restore_byte(at(7)).unwrap();
    image.extend(doc.pending_delta(&before).unwrap());
    assert!(doc.has_spilled_edits());
    replay(&original, image, base, &read_all(&mut doc));
    let full = capture(&doc);
    let base = full.len();
    replay(&original, full, base, &read_all(&mut doc));
    let before = doc.revision().unwrap();
    doc.undo().unwrap();
    assert!(doc.pending_delta(&before).is_none());
    let before = doc.revision().unwrap();
    doc.redo().unwrap();
    assert!(doc.pending_delta(&before).is_none());
    let before = doc.revision().unwrap();
    doc.overwrite(at(2), &[0x14]).unwrap();
    doc.overwrite(at(8), &[0x15]).unwrap();
    assert!(doc.pending_delta(&before).is_none());
    let before = doc.revision().unwrap();
    doc.insert(at(1), b"xyz").unwrap();
    assert!(doc.pending_delta(&before).is_none());
}

#[test]
fn a_recovered_layout_retains_sources_imports_literals_fills_and_an_empty_result() {
    let original = source(3 * MEMORY);
    let (mut doc, _) = spilling(original.clone());
    doc.overwrite_bulk(at(8), &vec![0x33; MEMORY]).unwrap();
    doc.overwrite_bulk(at(MEMORY * 2), &[0xaa; 200]).unwrap();
    doc.finish_bulk();
    doc.insert(at(4), b"literal").unwrap();
    doc.insert_fill(at(0), 57, 0x4c).unwrap();
    doc.delete(at(78), 19).unwrap();
    let mut editor = Editor::new(doc, false);
    editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
    for offset in [1, 33] {
        editor.dispatch(Command::Goto(at(offset))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
    }
    editor
        .dispatch(Command::FillBlock(BlockPattern::new(b"xyz").unwrap()))
        .unwrap();
    while matches!(
        editor.advance_block_fill().unwrap(),
        BlockFillProgress::Checking { .. }
    ) {}
    let doc = editor.document_mut();
    doc.stage_snapshot(at(105), Arc::new(Image(source(MEMORY + 19))), true)
        .unwrap();
    let image = capture(doc);
    replay(&original, image.clone(), image.len(), &read_all(doc));
    doc.delete(at(0), doc.len()).unwrap();
    let image = capture(doc);
    replay(&original, image.clone(), image.len(), &[]);
}

#[test]
fn a_fill_larger_than_four_gibibytes_has_a_small_image() {
    let (mut doc, _) = spilling(b"ABC".to_vec());
    let len = (1_u64 << 32) + 77;
    doc.insert_fill(at(1), len, 0xaa).unwrap();
    let image = capture(&doc);
    assert!(image.len() < 128);
    let (mut restored, _) = spilling(b"ABC".to_vec());
    let base = image.len();
    restored
        .restore_pending(Arc::new(Image(image)), base as u64, len + 3)
        .unwrap();
    assert_eq!(restored.len(), len + 3);
    let mut last = [0; 3];
    restored.read_at(FileOffset::new(len), &mut last).unwrap();
    assert_eq!(&last, b"\xAABC");
}

#[test]
fn damaged_or_unbounded_records_cannot_change_a_clean_document() {
    let original = vec![0; MEMORY + 12];
    let (mut doc, _) = spilling(original.clone());
    doc.overwrite_bulk(at(0), &vec![0x42; MEMORY]).unwrap();
    doc.overwrite_bulk(at(MEMORY), b"changed").unwrap();
    let len = original.len() as u64;
    let image = capture(&doc);
    let base = image.len() as u64;
    let (mut restored, store) = spilling(original.clone());
    let revision = restored.revision().unwrap();
    for at in [0, 8, 16, 20, 28, 29, 37, 45] {
        let mut bad = image.clone();
        let end = (at + 8).min(bad.len());
        bad[at..end].fill(0xff);
        assert!(
            restored
                .restore_pending(Arc::new(Image(bad)), base, len)
                .is_err(),
            "{at}"
        );
        assert!(revision.matches(&restored));
        assert_eq!(store.len(), 0);
    }
    let mut bad = image.clone();
    bad.extend_from_slice(&[0; 11]);
    assert!(
        restored
            .restore_pending(Arc::new(Image(bad)), base, len)
            .is_err()
    );
    store.state().fail_past = Some(3);
    assert!(
        restored
            .restore_pending(Arc::new(Image(image.clone())), base, len)
            .is_err()
    );
    assert!(revision.matches(&restored));
    assert_eq!(store.len(), 0);
    assert_eq!(read_all(&mut restored), original);
    store.state().fail_past = None;
    restored.overwrite(at(1), b"X").unwrap();
    assert!(
        restored
            .restore_pending(Arc::new(Image(image)), base, len)
            .is_err()
    );
    assert_eq!(read_all(&mut restored)[1], b'X');
}

#[test]
fn recovery_needs_no_larger_disk_budget_than_the_original_active_tiers() {
    let source = vec![0; MEMORY * 2];
    let (mut original, _) = spilling(source.clone());
    for offset in [0, MEMORY] {
        original
            .overwrite_bulk(at(offset), &vec![0x1D; MEMORY])
            .unwrap();
        let data = capture(&original);
        let mut next = Document::new(MemorySource::new(source.clone()));
        let mut budget = limits();
        budget.bytes = original.spill_usage().1 as usize;
        let store = SharedStore::default();
        next.attach_spill(Box::new(store.clone()), budget).unwrap();
        let len = data.len();
        next.restore_pending(Arc::new(Image(data)), len as u64, source.len() as u64)
            .unwrap();
        assert_eq!(next.pending_memory_entries(), MEMORY);
        assert!(store.len() <= budget.bytes as u64);
        assert_eq!(read_all(&mut next), read_all(&mut original));
        assert!(next.undo().unwrap());
        assert_eq!(read_all(&mut next), source);
        assert!(next.redo().unwrap());
        assert_eq!(read_all(&mut next), read_all(&mut original));
    }
}

#[test]
fn copies_and_clipped_windows_share_the_same_records_after_recovery() {
    let source = vec![0; MEMORY * 4];
    let (mut original, _) = spilling(source.clone());
    original.overwrite_bulk(at(0), &vec![0x1D; MEMORY]).unwrap();
    original.overwrite_bulk(at(MEMORY), b"X").unwrap();
    original.finish_bulk();
    original
        .transfer_block(
            FileRange {
                offset: at(12),
                len: (MEMORY - 21) as u64,
            },
            at(MEMORY * 2),
            BlockTransfer::Copy,
            BlockPlacement::Overwrite,
        )
        .unwrap();
    original.delete(at(100), 11).unwrap();
    original.restore_byte(at(1)).unwrap();
    let data = capture(&original);
    let len = data.len() as u64;
    let expected = read_all(&mut original);
    let store = SharedStore::default();
    let mut budget = limits();
    budget.bytes = original.spill_usage().1 as usize;
    budget.segments = original.spill_usage().0;
    let mut next = Document::new(MemorySource::new(source.clone()));
    next.attach_spill(Box::new(store.clone()), budget).unwrap();
    // Reject each truncation of the final window, even after writing a
    // valid earlier record. Do not retain bytes from an abandoned attempt.
    for removed in [1, 4, 9, 16, 24, 32] {
        let n = data.len() - removed;
        assert!(
            next.restore_pending(
                Arc::new(Image(data[..n].to_vec())),
                n as u64,
                original.len()
            )
            .is_err()
        );
        assert_eq!(store.len(), 0);
        assert!(!next.is_dirty());
    }
    next.restore_pending(Arc::new(Image(data)), len, original.len())
        .unwrap();
    assert_eq!(read_all(&mut next), expected);
    assert_eq!(next.spill_usage().0, budget.segments);
    let records = next.overlay.spill_copies();
    assert!(
        records
            .iter()
            .enumerate()
            .any(|(i, r)| records[..i].contains(r))
    );
    assert!(next.undo().unwrap());
    assert_eq!(read_all(&mut next), source);
    assert!(next.redo().unwrap());
    assert_eq!(read_all(&mut next), expected);
}
