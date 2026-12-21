//! A bad record cannot obscure newer bytes or authorize a different recovery.

use super::*;

fn flip(store: &SharedStore, (first, len): (u64, u32)) {
    let mut state = store.state();
    for at in [first, first + u64::from(len)] {
        state.bytes[at as usize] ^= 0x80;
    }
}

fn damaged() -> (Document<MemorySource>, SharedStore) {
    let (mut doc, store) = spilling(vec![0x11; MEMORY * 4]);
    doc.overwrite_bulk(at(0), &vec![0x22; MEMORY]).unwrap();
    doc.overwrite_bulk(at(MEMORY), &vec![0x33; MEMORY]).unwrap();
    doc.overwrite_bulk(at(MEMORY * 2), &[0x44; 4]).unwrap();
    doc.finish_bulk();
    doc.overwrite(at(3), &[0x55, 0x66]).unwrap();
    doc.restore_byte(at(5)).unwrap();
    flip(&store, doc.overlay.spill_copies()[0]);
    (doc, store)
}

#[test]
fn memory_and_restore_hide_a_failed_copy_pair() {
    let (mut doc, _store) = damaged();
    doc.overlay.clear_spill_cache();
    let mut bytes = [0; 3];
    doc.read_at(at(3), &mut bytes).unwrap();
    assert_eq!(bytes, [0x55, 0x66, 0x11]);
    assert!(doc.read_at(at(2), &mut bytes).is_err());
    let mut memory = [0; 4];
    doc.read_at(at(MEMORY * 2), &mut memory).unwrap();
    assert_eq!(memory, [0x44; 4]);
    doc.read_at(at(MEMORY), &mut bytes).unwrap();
    assert_eq!(bytes, [0x33; 3]);
}

#[test]
fn the_review_only_omits_named_windows_and_never_mutates_the_document() {
    let (mut doc, store) = damaged();
    let before = doc.revision().unwrap();
    let usage = doc.spill_usage();
    let review = doc.review_spill().unwrap().unwrap();
    assert_eq!(review.ranges()[0], 0..3);
    assert_eq!(review.ranges().len(), 2);
    assert_eq!(review.ranges()[1].start, 6);
    let mut expected = vec![0x11; 4 * MEMORY];
    expected[..MEMORY].fill(0x22);
    expected[MEMORY..MEMORY * 2].fill(0x33);
    expected[MEMORY * 2..MEMORY * 2 + 4].fill(0x44);
    expected[3..6].copy_from_slice(&[0x55, 0x66, 0x11]);
    for range in review.ranges() {
        expected[range.start as usize..range.end as usize].fill(0x11);
    }
    let mut copy = MemorySource::new(vec![0x11; 4 * MEMORY]);
    for (index, chunk) in expected.chunks(8191).enumerate() {
        let start = at(index * 8191);
        let mut out = vec![0; 8191];
        let count = review.read_at(&mut doc, start, &mut out).unwrap();
        assert_eq!(&out[..count], chunk);
        out.fill(0);
        let count = review
            .read_at_from(&doc, &mut copy, start, &mut out)
            .unwrap();
        assert_eq!(&out[..count], chunk);
    }
    review.verify(&doc).unwrap();
    assert!(doc.read_at(at(0), &mut [0]).is_err());
    assert!(before.matches(&doc));
    assert_eq!(doc.spill_usage(), usage);
    // A second fault can never be covered by the first permission.
    let second = doc.overlay.spill_copies()[1];
    flip(&store, second);
    assert!(review.verify(&doc).is_err());
    assert!(
        review
            .read_at(&mut doc, at(0), &mut vec![0; MEMORY])
            .is_err()
    );
    flip(&store, second);
    review.verify(&doc).unwrap();
    flip(&store, doc.overlay.spill_copies()[0]);
    assert!(review.verify(&doc).is_err());
    assert!(doc.review_spill().unwrap().is_none());
    assert!(doc.undo().unwrap());
    assert!(review.read_at(&mut doc, at(0), &mut [0]).is_err());
    assert!(doc.redo().unwrap());
    assert!(review.verify(&doc).is_err());
    let (mut foreign, _) = damaged();
    assert!(review.read_at(&mut foreign, at(0), &mut [0]).is_err());
}

#[test]
fn one_record_split_by_an_insert_names_both_current_ranges() {
    let (mut doc, store) = spilling(vec![0x11; MEMORY * 3]);
    doc.overwrite_bulk(at(0), &[0x22; 32]).unwrap();
    doc.overwrite_bulk(at(MEMORY), &vec![0x33; MEMORY]).unwrap();
    doc.finish_bulk();
    doc.insert(at(8), b"xyz").unwrap();
    let mut healthy = read_all(&mut doc);
    let record = doc.overlay.spill_copies()[0];
    assert_eq!(record, doc.overlay.spill_copies()[1]);
    // The last successful display read must not hide a later failure.
    doc.read_at(at(0), &mut [0]).unwrap();
    flip(&store, record);
    let review = doc.review_spill().unwrap().unwrap();
    assert_eq!(review.ranges(), &[0..8, 11..35]);
    healthy[..8].fill(0x11);
    healthy[11..35].fill(0x11);
    for (index, chunk) in healthy.chunks(MEMORY).enumerate() {
        let mut out = vec![0; chunk.len()];
        assert_eq!(
            review
                .read_at(&mut doc, at(index * MEMORY), &mut out)
                .unwrap(),
            chunk.len()
        );
        assert_eq!(out, chunk);
    }
    assert!(doc.read_at(at(11), &mut [0]).is_err());
    let mut actual = [0; 3];
    doc.read_at(at(8), &mut actual).unwrap();
    assert_eq!(&actual, b"xyz");
}

#[test]
fn a_truncated_tail_does_not_authorize_omitting_an_intact_copy() {
    let (mut doc, mut store) = spilling(vec![0; MEMORY * 3]);
    let _ = spill_from(&mut doc, 0, &[0x91; 4096]);
    let (last, len) = *doc.overlay.spill_copies().last().unwrap();
    store.truncate(last + u64::from(len)).unwrap();
    assert!(doc.review_spill().unwrap().is_none());
    store.truncate(last).unwrap();
    let review = doc.review_spill().unwrap().unwrap();
    assert_eq!(review.ranges().last().unwrap().end, MEMORY as u64);
    assert!(doc.read_at(at(MEMORY - 1), &mut [0]).is_err());
    let mut out = [0; 2];
    review.read_at(&mut doc, at(MEMORY - 1), &mut out).unwrap();
    assert_eq!(out, [0, 0x91]);
}

#[test]
fn a_transient_failure_of_either_copy_is_not_permission_to_drop_bytes() {
    let (doc, store) = damaged();
    let (first, len) = doc.overlay.spill_copies()[0];
    for at in [first, first + u64::from(len)] {
        store.state().unavailable = Some(at);
        assert!(
            matches!(doc.review_spill(), Err(Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock)
        );
    }
    store.state().unavailable = None;
    assert!(doc.review_spill().unwrap().is_some());
}

#[test]
fn a_fully_hidden_record_needs_no_permission_or_damaged_payload() {
    let (mut doc, store) = spilling(vec![0x11; MAX_EDIT_BYTES * 3]);
    doc.overwrite_bulk(at(8), &[0x22; 8]).unwrap();
    doc.overwrite_bulk(at(MAX_EDIT_BYTES), &vec![0x33; MAX_EDIT_BYTES])
        .unwrap();
    doc.finish_bulk();
    doc.overwrite(at(8), &[0x55; 8]).unwrap();
    doc.restore_byte(at(9)).unwrap();
    let expected = read_all(&mut doc);
    flip(&store, doc.overlay.spill_copies()[0]);
    assert!(doc.review_spill().unwrap().is_none());
    assert_eq!(read_all(&mut doc), expected);
}
