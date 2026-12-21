//! Splitting and relocating logical windows over immutable segments.

use super::*;

#[test]
fn restored_markers_and_sparse_gaps_survive_remap_and_another_flush() {
    let (mut doc, store) = spilling(vec![0; MEMORY * 4]);
    doc.overwrite_bulk(at(0), &[1, 2, 3]).unwrap();
    doc.overwrite_bulk(at(100), &[4, 5, 6]).unwrap();
    doc.overwrite_bulk(at(MEMORY), &vec![7; MEMORY]).unwrap();
    doc.finish_bulk();
    doc.restore_byte(at(1)).unwrap();
    assert_eq!(doc.pending_memory_entries(), 1);
    let mut before = vec![0; MEMORY * 4];
    before[..3].copy_from_slice(&[1, 0, 3]);
    before[100..103].copy_from_slice(&[4, 5, 6]);
    before[MEMORY..MEMORY * 2].fill(7);
    let mut model = before.clone();
    doc.insert(at(2), b"xyz").unwrap();
    model.splice(2..2, b"xyz".iter().copied());
    let size = store.len();
    let mut gap = [0xff; 64];
    doc.read_at(at(10), &mut gap).unwrap();
    assert_eq!(gap, [0; 64]);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.pending_memory_entries(), 1);
    assert_eq!(read_all(&mut doc), before);
    assert!(doc.redo().unwrap());
    assert_eq!(read_all(&mut doc), model);
    // The source is wholly inside a hole between two runs.
    doc.transfer_block(
        FileRange {
            offset: at(12),
            len: 32,
        },
        at(100_000),
        BlockTransfer::Copy,
        BlockPlacement::Overwrite,
    )
    .unwrap();
    model[100_000..100_032].fill(0);
    assert_eq!(store.len(), size);
    let segments = doc.spill_usage().0;
    doc.transfer_block(
        FileRange {
            offset: at(12),
            len: 32,
        },
        at(70),
        BlockTransfer::Copy,
        BlockPlacement::Insert,
    )
    .unwrap();
    model.splice(70..70, [0; 32]);
    // The insertion splits one existing window between its first and
    // last run. The empty source adds no third window and no record.
    assert_eq!(doc.spill_usage().0, segments + 1);
    let copies = doc.overlay.spill_copies();
    assert_eq!(copies[1], copies[2]);
    assert_eq!(store.len(), size);
    doc.overwrite(at(5), &[9; 6]).unwrap();
    model[5..11].fill(9);
    doc.overwrite(at(3 * MEMORY), &vec![8; MEMORY]).unwrap();
    model[3 * MEMORY..4 * MEMORY].fill(8);
    assert_eq!(read_all(&mut doc), model);
    let stored = store.len();
    for _ in 0..5 {
        assert!(doc.undo().unwrap());
    }
    assert_eq!(read_all(&mut doc), before);
    for _ in 0..5 {
        assert!(doc.redo().unwrap());
    }
    assert_eq!(read_all(&mut doc), model);
    assert_eq!(stored, store.len());
}

#[test]
fn clipped_views_above_four_gib_keep_exact_offsets_and_do_not_grow_the_store() {
    #[derive(Debug)]
    struct Sparse;
    impl ByteSource for Sparse {
        fn len(&self) -> u64 {
            u64::MAX - 4
        }
        fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
            assert!(offset.get() <= self.len() - out.len() as u64);
            out.fill(0);
            Ok(out.len())
        }
    }
    let store = SharedStore::default();
    let mut doc = Document::new(Sparse);
    doc.attach_spill(Box::new(store.clone()), limits()).unwrap();
    let high = (1_u64 << 32) - 5;
    let at = FileOffset::new;
    doc.overwrite_bulk(at(high), &vec![1; MEMORY]).unwrap();
    doc.overwrite_bulk(at(0), &[2]).unwrap();
    doc.finish_bulk();
    doc.insert(at(high + 4), b"abc").unwrap();
    let mut buf = [0; 12];
    doc.read_at(at(high), &mut buf).unwrap();
    assert_eq!(buf, [1, 1, 1, 1, 97, 98, 99, 1, 1, 1, 1, 1]);
    let stored = store.len();
    let dest = doc.len() - buf.len() as u64;
    let block = FileRange {
        offset: at(high),
        len: buf.len() as u64,
    };
    doc.transfer_block(
        block,
        at(dest),
        BlockTransfer::Copy,
        BlockPlacement::Overwrite,
    )
    .unwrap();
    let mut tail = [0; 12];
    doc.read_at(at(dest), &mut tail).unwrap();
    assert_eq!(tail, buf);
    let revision = doc.revision().unwrap();
    assert!(matches!(
        doc.insert(at(high), b"zz"),
        Err(Error::OutOfBounds { .. })
    ));
    assert!(revision.matches(&doc));
    assert!(doc.undo().unwrap());
    doc.read_at(at(dest), &mut tail).unwrap();
    assert_eq!(tail, [0; 12]);
    assert!(doc.redo().unwrap());
    doc.read_at(at(dest), &mut tail).unwrap();
    assert_eq!(tail, buf);
    assert_eq!(store.len(), stored);
}

#[test]
fn segment_budget_and_full_store_failures_preserve_redo_and_both_tiers() {
    let store = SharedStore::default();
    let mut doc = Document::new(MemorySource::new(vec![0; MEMORY * 2]));
    doc.attach_spill(
        Box::new(store.clone()),
        SpillLimits {
            segments: 3,
            ..limits()
        },
    )
    .unwrap();
    doc.overwrite_bulk(at(0), &vec![1; MEMORY]).unwrap();
    doc.overwrite_bulk(at(MEMORY), &[2]).unwrap();
    doc.finish_bulk();
    doc.overwrite(at(MEMORY + 1), &[3]).unwrap();
    assert!(doc.undo().unwrap());
    let before = read_all(&mut doc);
    let revision = doc.revision().unwrap();
    let usage = doc.spill_usage();
    let memory = doc.pending_memory_entries();
    store.state().fail_past = Some(usage.1 as usize + 4);
    assert!(matches!(doc.insert(at(13), b"AB"), Err(Error::Io(_))));
    assert_eq!(doc.spill_usage(), usage);
    store.state().fail_past = None;
    assert!(matches!(
        doc.insert(at(13), b"AB"),
        Err(Error::LimitExceeded {
            resource: SpillLimits::SEGMENT_RESOURCE,
            limit: 3
        })
    ));
    assert_eq!(doc.spill_usage(), usage);
    assert_eq!(doc.pending_memory_entries(), memory);
    assert!(revision.matches(&doc));
    assert_eq!(read_all(&mut doc), before);
    assert!(doc.redo().unwrap());
    assert_eq!(read_all(&mut doc)[MEMORY + 1], 3);
}

#[test]
fn a_damaged_dormant_window_does_not_consume_history_or_publish_a_partial_edit() {
    let (mut doc, store) = spilling(vec![0; MEMORY * 3]);
    doc.overwrite_bulk(at(0), &vec![1; MEMORY]).unwrap();
    doc.overwrite_bulk(at(MEMORY), &[2]).unwrap();
    doc.finish_bulk();
    let before = read_all(&mut doc);
    let (offset, len) = doc.overlay.spill_copies()[0];
    doc.delete(at(0), MEMORY as u64).unwrap();
    let after = read_all(&mut doc);
    let revision = doc.revision().unwrap();
    let damage = || {
        let mut state = store.state();
        for copy in [offset, offset + u64::from(len)] {
            state.bytes[copy as usize + 50] ^= 1;
        }
    };
    damage();
    assert!(doc.undo().is_err());
    assert!(revision.matches(&doc));
    assert_eq!(read_all(&mut doc), after);
    damage();
    assert!(doc.undo().unwrap());
    assert_eq!(read_all(&mut doc), before);
    damage();
    let stored = store.len();
    let prior = doc.revision().unwrap();
    assert!(doc.insert(at(MEMORY + 1), b"x").is_err());
    assert_eq!(store.len(), stored);
    assert!(prior.matches(&doc));
    damage();
    assert!(doc.redo().unwrap());
    assert_eq!(read_all(&mut doc), after);
}
