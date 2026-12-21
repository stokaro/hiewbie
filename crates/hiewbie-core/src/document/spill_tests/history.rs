//! Failure and retry at the boundary between memory and immutable records.

use super::*;

fn corrupt(store: &SharedStore, (first, len): (u64, u32)) {
    let mut state = store.state();
    for at in [first, first + u64::from(len)] {
        state.bytes[at as usize] ^= 1;
    }
}

fn failed_step(document: &mut Document<MemorySource>, redo: bool, kind: io::ErrorKind) {
    let revision = document.revision().unwrap();
    let before = (
        document.is_dirty(),
        document.spill_usage(),
        document.pending_memory_entries(),
        document.history_bytes,
        document.undo.len(),
        document.redo.len(),
    );
    let error = if redo {
        document.redo()
    } else {
        document.undo()
    }
    .unwrap_err();
    assert!(
        matches!(&error, Error::Io(error) if error.kind() == kind),
        "{error:?}"
    );
    assert!(revision.matches(document));
    assert_eq!(
        before,
        (
            document.is_dirty(),
            document.spill_usage(),
            document.pending_memory_entries(),
            document.history_bytes,
            document.undo.len(),
            document.redo.len(),
        )
    );
}

#[test]
fn damaged_or_missing_run_is_retryable_on_both_stacks() {
    let original = vec![0; MEMORY * 4];
    let (mut document, store) = spilling(original.clone());
    for block in 0..4 {
        document
            .overwrite_bulk(at(block * MEMORY), &vec![7; MEMORY])
            .unwrap();
    }
    let segment = document.overlay.spill_copies()[0];
    // Load the first segment into the cache before damaging both copies.
    document.read_at(at(0), &mut [0]).unwrap();
    corrupt(&store, segment);
    failed_step(&mut document, false, io::ErrorKind::InvalidData);
    assert_eq!(document.source().as_slice(), original);
    corrupt(&store, segment);
    assert_eq!(read_all(&mut document), vec![7; MEMORY * 4]);
    assert!(document.undo().unwrap());
    assert_eq!(read_all(&mut document), original);
    assert!(
        document
            .attach_spill(Box::new(SharedStore::default()), limits())
            .is_err()
    );
    let last = store.state().bytes.split_off(segment.0 as usize);
    failed_step(&mut document, true, io::ErrorKind::UnexpectedEof);
    assert_eq!(read_all(&mut document), original);
    store.state().bytes.extend_from_slice(&last);
    corrupt(&store, segment);
    failed_step(&mut document, true, io::ErrorKind::InvalidData);
    corrupt(&store, segment);
    assert!(document.redo().unwrap());
    assert_eq!(read_all(&mut document), vec![7; MEMORY * 4]);
    assert_eq!(document.source().as_slice(), original);
    assert!(document.undo().unwrap());
    document.discard();
    assert_eq!(store.len(), 0);
    assert!(!document.redo().unwrap());
}

#[test]
fn overlapping_moves_check_superseded_records_before_switching() {
    let original = vec![0; 4 * MEMORY];
    let (mut document, store) = spilling(original.clone());
    let data = vec![1; MEMORY];
    document.overwrite_bulk(at(0), &data).unwrap();
    document.overwrite_bulk(at(MEMORY), &[2]).unwrap();
    document.finish_bulk();
    let old = document.overlay.spill_copies()[0];
    document.restore_byte(at(0)).unwrap();
    document.overwrite(at(1), &[3]).unwrap();
    document
        .overwrite(at(MEMORY + 1), &data[..MEMORY - 3])
        .unwrap();
    let before = read_all(&mut document);
    assert_eq!(document.pending_memory_entries(), MEMORY);
    document.overwrite_bulk(at(MEMORY * 2), &data).unwrap();
    let after = read_all(&mut document);
    assert!(!document.overlay.spill_copies().contains(&old));
    let stored = store.len();
    corrupt(&store, old);
    failed_step(&mut document, false, io::ErrorKind::InvalidData);
    assert_eq!(read_all(&mut document), after);
    corrupt(&store, old);
    store.state().fail_past = Some(stored as usize);
    for _ in 0..3 {
        assert!(document.undo().unwrap());
        assert_eq!(read_all(&mut document), before);
        assert_eq!(document.pending_memory_entries(), MEMORY);
        assert!(document.redo().unwrap());
        assert_eq!(read_all(&mut document), after);
        assert_eq!(store.len(), stored);
    }
    assert!(document.undo().unwrap());
    assert!(document.undo().unwrap());
    assert!(document.undo().unwrap());
    corrupt(&store, old);
    failed_step(&mut document, false, io::ErrorKind::InvalidData);
    corrupt(&store, old);
    assert!(document.undo().unwrap());
    assert_eq!(document.pending_memory_entries(), 1);
    assert!(document.undo().unwrap());
    assert_eq!(read_all(&mut document), original);
    assert_eq!(document.source().as_slice(), original);
}

#[test]
fn full_store_preserves_the_previous_history_and_redo_branch() {
    let (mut document, store) = spilling(vec![0; MEMORY * 2]);
    document.overwrite(at(0), &vec![1; MEMORY]).unwrap();
    document.overwrite(at(0), &[2]).unwrap();
    assert!(document.undo().unwrap());
    let before = read_all(&mut document);
    let revision = document.revision().unwrap();
    store.state().fail_past = Some(64);
    let error = document.overwrite_bulk(at(MEMORY), &[3]).unwrap_err();
    assert!(matches!(error, Error::Io(e) if e.kind() == io::ErrorKind::StorageFull));
    assert!(revision.matches(&document));
    assert_eq!(read_all(&mut document), before);
    assert_eq!(store.len(), 0);
    assert!(document.redo().unwrap());
    assert_eq!(read_all(&mut document)[0], 2);
    assert!(document.undo().unwrap());
    store.state().fail_past = None;
    document.overwrite_bulk(at(MEMORY), &[3]).unwrap();
    assert!(!document.redo().unwrap());
    assert!(document.undo().unwrap());
    assert_eq!(read_all(&mut document), before);
    assert!(document.undo().unwrap());
    assert!(!document.is_dirty());
    document.overwrite(at(3), &[4]).unwrap();
    assert!(!document.redo().unwrap());
    assert_eq!(read_all(&mut document)[3], 4);
    assert_eq!(
        store.len(),
        0,
        "the only reference was in the abandoned redo branch"
    );
}

#[test]
fn history_limits_apply_before_appending_individual_moves() {
    let (mut document, store) = spilling(vec![0; MEMORY + 1]);
    document.overwrite(at(0), &vec![1; MEMORY]).unwrap();
    for step in 1..MAX_HISTORY_ENTRIES {
        document
            .overwrite(at(0), &[if step % 2 == 0 { 1 } else { 2 }])
            .unwrap();
    }
    let revision = document.revision().unwrap();
    assert!(matches!(
        document.overwrite_bulk(at(MEMORY), &[2]),
        Err(Error::LimitExceeded {
            resource: "undo/redo command count",
            limit: MAX_HISTORY_ENTRIES
        })
    ));
    assert!(revision.matches(&document));
    assert_eq!(store.len(), 0);
    assert!(document.undo().unwrap());
    document.overwrite_bulk(at(MEMORY), &[2]).unwrap();
    assert!(document.has_spilled_edits());
    assert!(document.undo().unwrap());
    assert_eq!(document.pending_memory_entries(), MEMORY);
    assert!(document.redo().unwrap());
    assert_eq!(read_all(&mut document)[MEMORY], 2);
}

#[test]
fn one_run_can_exceed_both_per_command_history_limits() {
    // At 512 bytes per step the inverse and forward memory values alone
    // would exceed 8 MiB. The run needs just the active tier and index.
    let step = [0x71; 512];
    let size = (MAX_HISTORY_ENTRIES + 1) * step.len();
    let (mut document, store) = spilling(vec![0; size]);
    for offset in (0..size).step_by(step.len()) {
        document.overwrite_bulk(at(offset), &step).unwrap();
    }
    document.finish_bulk();
    let stored = store.len();
    assert!(stored > size as u64);
    assert_eq!(document.undo.len(), 1);
    assert_eq!(document.history_bytes, 0);
    assert!(document.undo().unwrap());
    assert_eq!(document.pending_memory_entries(), 0);
    assert_eq!(document.spill_usage(), (0, stored));
    assert!(read_all(&mut document).iter().all(|&b| b == 0));
    assert!(document.redo().unwrap());
    assert!(read_all(&mut document).iter().all(|&b| b == 0x71));
    assert_eq!(store.len(), stored);
    document.rebase(MemorySource::new(vec![0x71; size]));
    assert_eq!(store.len(), 0);
    assert!(!document.undo().unwrap());
    assert!(!document.redo().unwrap());
}

#[test]
fn store_changes_cannot_shrink_memory_below_a_dormant_tier() {
    let mut document = Document::new(MemorySource::new(vec![0; MEMORY + 1]));
    document.overwrite_bulk(at(0), &vec![1; MEMORY]).unwrap();
    document.overwrite_bulk(at(MEMORY), &[1]).unwrap();
    assert!(document.undo().unwrap());
    assert!(
        document
            .attach_spill(Box::new(SharedStore::default()), limits())
            .is_err()
    );
    assert!(document.redo().unwrap());
    assert_eq!(document.pending_memory_entries(), MEMORY + 1);
}

#[test]
fn failed_batch_preserves_dormant_segments_until_a_real_branch_commits() {
    let (mut document, store) = spilling(vec![0; MEMORY + 1]);
    document.overwrite_bulk(at(0), &vec![1; MEMORY]).unwrap();
    document.overwrite_bulk(at(MEMORY), &[2]).unwrap();
    let stored = store.len();
    assert!(stored > 0);
    assert!(document.undo().unwrap());
    let revision = document.revision().unwrap();
    // Exceed the memory bound with Redo still referencing the old index.
    let batch = [
        LiteralReplacement {
            offset: at(0),
            removed: 1,
            bytes: vec![3],
        },
        LiteralReplacement {
            offset: at(1),
            removed: MEMORY as u64,
            bytes: vec![4; MEMORY],
        },
    ];
    store.state().fail_past = Some(stored as usize + 32);
    assert!(matches!(
        document.replace_many_literal(&batch),
        Err(Error::Io(_))
    ));
    store.state().fail_past = None;
    document.overwrite_bulk(at(0), &[0]).unwrap();
    assert!(revision.matches(&document));
    assert_eq!(store.len(), stored);
    assert!(document.redo().unwrap());
    assert_eq!(read_all(&mut document)[MEMORY], 2);
    assert!(document.undo().unwrap());
    assert!(document.replace_many_literal(&batch[..1]).unwrap());
    assert_eq!(store.len(), 0);
    assert!(!document.redo().unwrap());
    assert_eq!(read_all(&mut document)[0], 3);
    assert!(document.undo().unwrap());
    assert!(!document.is_dirty());
}
