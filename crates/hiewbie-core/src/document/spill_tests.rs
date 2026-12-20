//! Pending overwrites kept on disk past the memory bound (ADR 0017).

mod history;

use std::{
    io,
    sync::{Arc, Mutex, PoisonError},
};

use super::*;
use crate::{
    PatchPlan,
    block::{BlockPlacement, BlockTransfer},
    formats::FileRange,
};

#[derive(Debug, Default)]
struct StoreState {
    bytes: Vec<u8>,
    /// Appends fail once the store would pass this length.
    fail_past: Option<usize>,
}

/// A store in memory whose state the test can inspect and damage.
#[derive(Clone, Debug, Default)]
struct SharedStore(Arc<Mutex<StoreState>>);

impl SharedStore {
    fn state(&self) -> std::sync::MutexGuard<'_, StoreState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SpillStore for SharedStore {
    fn len(&self) -> u64 {
        self.state().bytes.len() as u64
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.state();
        if let Some(limit) = state.fail_past
            && state.bytes.len() + bytes.len() > limit
        {
            // A partial write, as a full disk leaves it.
            let room = limit.saturating_sub(state.bytes.len());
            state.bytes.extend_from_slice(&bytes[..room]);
            return Err(io::Error::new(
                io::ErrorKind::StorageFull,
                "injected full disk",
            ));
        }
        state.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn read_exact_at(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let state = self.state();
        let start = usize::try_from(offset).map_err(io::Error::other)?;
        let bytes = state
            .bytes
            .get(start..start + out.len())
            .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
        out.copy_from_slice(bytes);
        Ok(())
    }

    fn truncate(&mut self, len: u64) -> io::Result<()> {
        let len = usize::try_from(len).map_err(io::Error::other)?;
        self.state().bytes.truncate(len);
        Ok(())
    }
}

/// A small memory bound, so that a test moves to disk often.
const MEMORY: usize = MAX_EDIT_BYTES;

fn limits() -> SpillLimits {
    SpillLimits {
        memory_entries: MEMORY,
        ..SpillLimits::default()
    }
}

fn spilling(source: Vec<u8>) -> (Document<MemorySource>, SharedStore) {
    let store = SharedStore::default();
    let mut document = Document::new(MemorySource::new(source));
    document
        .attach_spill(Box::new(store.clone()), limits())
        .unwrap();
    (document, store)
}

fn read_all<S: ByteSource>(document: &mut Document<S>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut buffer = vec![0; MAX_READ_BYTES];
    while (bytes.len() as u64) < document.len() {
        let count = document
            .read_at(FileOffset::new(bytes.len() as u64), &mut buffer)
            .unwrap();
        bytes.extend_from_slice(&buffer[..count]);
    }
    bytes
}

fn at(offset: usize) -> FileOffset {
    FileOffset::new(offset as u64)
}

/// Bulk overwrites of `bytes` every `stride` bytes until the disk tier holds
/// data. Returns the offset after the last one.
fn spill_from<S: ByteSource>(document: &mut Document<S>, mut start: usize, bytes: &[u8]) -> usize {
    while !document.has_spilled_edits() {
        document.overwrite_bulk(at(start), bytes).unwrap();
        start += bytes.len();
    }
    start
}

/// A deterministic sequence for offsets and bytes.
struct Sequence(u64);

impl Sequence {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

fn source(len: usize) -> Vec<u8> {
    (0..len).map(|index| (index % 251) as u8).collect()
}

/// The pending patches that the model implies.
fn model_patches(original: &[u8], model: &[u8]) -> Vec<Patch> {
    let mut patches: Vec<Patch> = Vec::new();
    for (index, (&old, &new)) in original.iter().zip(model).enumerate() {
        if old == new {
            continue;
        }
        match patches.last_mut() {
            Some(patch) if patch.offset.get() + patch.bytes.len() as u64 == index as u64 => {
                patch.bytes.push(new);
            }
            _ => patches.push(Patch {
                offset: at(index),
                bytes: vec![new],
            }),
        }
    }
    patches
}

/// A forward run of bulk overwrites that replaces many times the memory bound
/// reads back exactly and retains just one reversible run.
#[test]
fn bulk_overwrites_past_the_memory_bound_read_back_exactly() {
    let original = source(1024 * 1024);
    let (mut document, store) = spilling(original.clone());
    let mut model = original.clone();
    let replacement = [0xA5; 1000];
    let mut largest = 0;
    for start in (0..original.len() - replacement.len()).step_by(1024) {
        document.overwrite_bulk(at(start), &replacement).unwrap();
        model[start..start + replacement.len()].copy_from_slice(&replacement);
        largest = largest.max(document.pending_memory_entries());
    }
    assert!(largest <= MEMORY, "{largest} entries in memory");
    assert!(document.has_spilled_edits());
    let (segments, stored) = document.spill_usage();
    assert!(segments > 1);
    assert_eq!(stored, store.len());
    assert_eq!(document.undo.len(), 1);
    assert!(document.undo().unwrap());
    assert!(!document.undo().unwrap());
    assert!(!document.is_dirty());
    assert_eq!(document.pending_memory_entries(), 0);
    assert_eq!(read_all(&mut document), original);
    assert_eq!(document.spill_usage(), (0, stored));
    assert!(document.redo().unwrap());
    assert!(!document.redo().unwrap());
    assert_eq!(document.spill_usage(), (segments, stored));
    assert!(document.is_dirty());
    assert_eq!(read_all(&mut document), model);
    let patches = model_patches(&original, &model);
    assert_eq!(document.patches().unwrap(), patches);
    let plan = PatchPlan::new(&document).unwrap();
    assert_eq!(plan.ranges().len(), patches.len());
}

/// Swap one model span with its inverse without saving 2,000 full documents.
fn replay_span(model: &mut [u8], from: &mut Vec<(usize, Vec<u8>)>, to: &mut Vec<(usize, Vec<u8>)>) {
    if let Some((offset, mut bytes)) = from.pop() {
        model[offset..offset + bytes.len()].swap_with_slice(&mut bytes);
        to.push((offset, bytes));
    }
}

/// Mixed commands include individual bulk steps, restores and history forks.
/// Check each read, then walk both stacks through every surviving move.
#[test]
fn random_edits_over_the_disk_tier_match_a_model() {
    let original = source(300 * 1024);
    let (mut document, _store) = spilling(original.clone());
    let mut model = original.clone();
    let mut sequence = Sequence(0x9E37_79B9_7F4A_7C15);
    let mut undo = Vec::new();
    let mut redo = Vec::new();
    for step in 0..2000 {
        let offset = sequence.below(original.len() - 600);
        let len = 1 + sequence.below(512);
        // Some bytes equal the original, so that restored markers appear.
        let bytes: Vec<u8> = (0..len)
            .map(|index| {
                if sequence.below(4) == 0 {
                    original[offset + index]
                } else {
                    sequence.next() as u8
                }
            })
            .collect();
        match sequence.below(10) {
            action @ 0..=8 => {
                let (result, replacement) = match action {
                    0..=5 => {
                        let result = document.overwrite_bulk(at(offset), &bytes);
                        document.finish_bulk();
                        (result, &bytes[..])
                    }
                    6 | 7 => (document.overwrite(at(offset), &bytes), &bytes[..]),
                    _ => (
                        document.restore_byte(at(offset)),
                        &original[offset..=offset],
                    ),
                };
                match result {
                    Ok(()) => {
                        let target = &mut model[offset..offset + replacement.len()];
                        if target != replacement {
                            undo.push((offset, target.to_vec()));
                            redo.clear();
                            target.copy_from_slice(replacement);
                        }
                    }
                    Err(Error::LimitExceeded {
                        resource: "pending edited bytes",
                        ..
                    }) if action > 5 => {}
                    Err(error) => panic!("step {step}: {error}"),
                }
            }
            _ if sequence.below(2) == 0 => {
                assert_eq!(document.undo().unwrap(), !undo.is_empty(), "step {step}");
                replay_span(&mut model, &mut undo, &mut redo);
            }
            _ => {
                assert_eq!(document.redo().unwrap(), !redo.is_empty(), "step {step}");
                replay_span(&mut model, &mut redo, &mut undo);
            }
        }
        assert!(document.pending_memory_entries() <= MEMORY, "step {step}");
        let mut window = vec![0; 1024];
        let start = offset
            .saturating_sub(256)
            .min(original.len() - window.len());
        document.read_at(at(start), &mut window).unwrap();
        assert_eq!(window, model[start..start + 1024], "step {step}");
        if step % 500 == 0 {
            assert_eq!(read_all(&mut document), model, "step {step}");
        }
    }
    assert!(document.has_spilled_edits());
    assert_eq!(read_all(&mut document), model);
    assert_eq!(
        document.patches().unwrap(),
        model_patches(&original, &model)
    );
    let end = model.clone();
    let count = undo.len();
    let stored = document.spill_usage().1;
    while !undo.is_empty() {
        let segments = document.spill_usage().0;
        assert!(document.undo().unwrap());
        replay_span(&mut model, &mut undo, &mut redo);
        assert!(document.pending_memory_entries() <= MEMORY);
        if segments != document.spill_usage().0 {
            assert_eq!(read_all(&mut document), model);
        }
    }
    assert!(!document.undo().unwrap());
    assert_eq!(read_all(&mut document), original);
    assert!(!document.is_dirty());
    for _ in 0..count {
        assert!(document.redo().unwrap());
        replay_span(&mut model, &mut redo, &mut undo);
        assert!(document.pending_memory_entries() <= MEMORY);
    }
    assert_eq!(model, end);
    assert_eq!(read_all(&mut document), end);
    assert_eq!(document.spill_usage().1, stored);
}

/// Moving bytes would shift every offset on disk, so structural edits wait for
/// a save or a discard. The refusal changes nothing.
#[test]
fn structural_edits_wait_while_edits_are_on_disk() {
    let original = source(256 * 1024);
    let (mut document, store) = spilling(original.clone());
    spill_from(&mut document, 0, &[0xEE; 2048]);
    let expected = read_all(&mut document);
    let generation = document.generation();
    let refused = |result: Result<(), Error>| {
        assert!(
            matches!(result, Err(Error::Unavailable(notice)) if notice == SPILLED_NOTICE),
            "{result:?}"
        );
    };
    refused(document.insert(at(10), b"xyz"));
    refused(document.delete(at(10), 3));
    refused(document.truncate(at(100)));
    refused(document.insert_fill(at(10), 4, 0));
    refused(
        document
            .replace_many_literal(&[LiteralReplacement {
                offset: at(10),
                removed: 1,
                bytes: b"ab".to_vec(),
            }])
            .map(|_| ()),
    );
    refused(
        document
            .transfer_block(
                FileRange {
                    offset: at(0),
                    len: 16,
                },
                at(64),
                BlockTransfer::Copy,
                BlockPlacement::Overwrite,
            )
            .map(|_| ()),
    );
    assert_eq!(document.generation(), generation);
    assert_eq!(read_all(&mut document), expected);

    // Discard empties both tiers and the store; structural edits work again.
    document.discard();
    assert!(!document.is_dirty());
    assert!(!document.has_spilled_edits());
    assert_eq!(store.len(), 0);
    assert_eq!(read_all(&mut document), original);
    document.insert(at(10), b"xyz").unwrap();
    assert_eq!(document.len(), original.len() as u64 + 3);
}

/// A store that fails partway through a move to disk leaves the document,
/// its history and the store as they were.
#[test]
fn a_failed_store_write_changes_nothing() {
    let original = source(512 * 1024);
    let (mut document, store) = spilling(original.clone());
    let mut start = spill_from(&mut document, 0, &[0x11; 4096]);
    // Fill memory up to the bound again, then let the next move fail.
    while document.pending_memory_entries() + 4096 <= MEMORY {
        document.overwrite_bulk(at(start), &[0x22; 4096]).unwrap();
        start += 4096;
    }
    let expected = read_all(&mut document);
    let stored = store.len();
    let memory = document.pending_memory_entries();
    let generation = document.generation();
    store.state().fail_past = Some(stored as usize + 100);
    let error = document
        .overwrite_bulk(at(start), &[0x33; 4096])
        .unwrap_err();
    assert!(
        matches!(&error, Error::Io(error) if error.kind() == io::ErrorKind::StorageFull),
        "{error:?}"
    );
    assert_eq!(store.len(), stored, "the partial segment is truncated away");
    assert_eq!(document.pending_memory_entries(), memory);
    assert_eq!(document.generation(), generation);
    assert_eq!(read_all(&mut document), expected);

    // The same write succeeds once the store has room again.
    store.state().fail_past = None;
    document.overwrite_bulk(at(start), &[0x33; 4096]).unwrap();
    let mut model = expected;
    model[start..start + 4096].fill(0x33);
    assert_eq!(read_all(&mut document), model);
}

/// The store's bounds fail with their resource and limit, before anything
/// changes.
#[test]
fn spill_limits_fail_precisely() {
    for (limits, resource, limit) in [
        (
            SpillLimits {
                memory_entries: MEMORY,
                bytes: 200 * 1024,
                segments: MAX_SPILL_SEGMENTS,
            },
            "spilled pending edit bytes",
            200 * 1024,
        ),
        (
            SpillLimits {
                memory_entries: MEMORY,
                bytes: MAX_SPILL_BYTES,
                segments: 3,
            },
            "spilled pending edit segments",
            3,
        ),
    ] {
        let store = SharedStore::default();
        let mut document = Document::new(MemorySource::new(source(1024 * 1024)));
        document
            .attach_spill(Box::new(store.clone()), limits)
            .unwrap();
        let mut start = 0;
        let error = loop {
            let before = read_all(&mut document);
            match document.overwrite_bulk(at(start), &[0x77; 4096]) {
                Ok(()) => start += 4096,
                Err(error) => {
                    assert_eq!(read_all(&mut document), before);
                    break error;
                }
            }
            assert!(start < 1024 * 1024, "{resource} was not reached");
        };
        assert!(
            matches!(error, Error::LimitExceeded { resource: r, limit: l } if r == resource && l == limit),
            "{error:?}"
        );
        assert!(store.len() <= limits.bytes as u64);
        assert!(error.to_string().contains(resource));
    }
}

/// Every segment is stored twice. A damaged byte in one copy is read from
/// the other copy, so the pending edits stay intact.
#[test]
fn a_damaged_copy_is_read_from_the_other_one() {
    let (mut document, store) = spilling(source(512 * 1024));
    let mut start = 0;
    while document.spill_usage().0 < 3 {
        document.overwrite_bulk(at(start), &[0x5A; 4096]).unwrap();
        start += 4096;
    }
    let expected = read_all(&mut document);
    let patches = document.patches().unwrap();
    // Damage the first copy of even segments and the second of odd ones.
    for (index, (first, len)) in document.overlay.spill_copies().into_iter().enumerate() {
        let copy = first + if index % 2 == 0 { 0 } else { u64::from(len) };
        store.state().bytes[copy as usize + 100] ^= 1;
    }
    document.overlay.clear_spill_cache();
    assert_eq!(read_all(&mut document), expected);
    assert_eq!(document.patches().unwrap(), patches);
    assert!(document.undo().unwrap());
    assert!(document.redo().unwrap());
    assert_eq!(read_all(&mut document), expected);
}

/// Damage to both copies, or bytes this document did not write, fails every
/// read of that segment with the integrity error. The rest of the pending
/// edits stays readable and pending, and discard releases the store.
#[test]
fn corrupted_or_foreign_spill_data_is_refused() {
    for damage in ["flip", "foreign"] {
        let (mut document, store) = spilling(source(256 * 1024));
        let end = spill_from(&mut document, 0, &[0x5A; 4096]);
        let (first, len) = document.overlay.spill_copies()[0];
        for copy in [first, first + u64::from(len)] {
            let copy = copy as usize;
            let mut state = store.state();
            match damage {
                "flip" => state.bytes[copy + 100] ^= 1,
                // Well-formed bytes in the same place, but not the ones
                // this document wrote: the header stays, the data changes.
                _ => state.bytes[copy + 44..copy + 44 + 4096].fill(0xA5),
            }
        }
        document.overlay.clear_spill_cache();
        let mut buffer = [0; 16];
        let error = document.read_at(at(0), &mut buffer).unwrap_err();
        assert_eq!(
            error.to_string(),
            "byte source: spilled pending edits failed their integrity check",
            "{damage}"
        );
        assert!(document.patches().is_err());
        assert!(document.is_dirty());
        assert!(document.is_byte_modified(at(0)));
        // The overwrite that caused the move is still in memory.
        document.read_at(at(end - 16), &mut buffer).unwrap();
        assert_eq!(buffer, [0x5A; 16]);
        // Discard still works and drops the damaged store.
        document.discard();
        assert_eq!(store.len(), 0);
        document.read_at(at(0), &mut buffer).unwrap();
    }
}

/// A successful save rebases the document, which empties both tiers and the
/// store.
#[test]
fn rebase_releases_the_store() {
    let original = source(256 * 1024);
    let (mut document, store) = spilling(original);
    spill_from(&mut document, 0, &[0x42; 4096]);
    assert!(store.len() > 0);
    let saved = read_all(&mut document);
    document.rebase(MemorySource::new(saved.clone()));
    assert!(!document.is_dirty());
    assert!(!document.has_spilled_edits());
    assert_eq!(store.len(), 0);
    assert_eq!(document.pending_memory_entries(), 0);
    assert_eq!(read_all(&mut document), saved);
}

/// Restoring a spilled byte exposes the baseline. Undo returns the original
/// disk reference, then crosses the move and the edit that preceded the run.
#[test]
fn undo_preserves_the_edit_that_preceded_a_move_to_disk() {
    let original = source(256 * 1024);
    let (mut document, _store) = spilling(original.clone());
    document.overwrite(at(0), b"ab").unwrap();
    spill_from(&mut document, 4096, &[0x99; 4096]);
    let moved = read_all(&mut document);
    let entries = document.pending_memory_entries();
    let mut byte = [0];
    document.read_at(at(0), &mut byte).unwrap();
    assert_eq!(byte, *b"a");

    document.restore_byte(at(4096)).unwrap();
    document.read_at(at(4096), &mut byte).unwrap();
    assert_eq!(byte[0], original[4096]);
    assert!(!document.is_byte_modified(at(4096)));
    document.overwrite(at(4097), &[original[4097]]).unwrap();
    assert!(!document.is_byte_modified(at(4097)));
    assert!(document.undo().unwrap());
    assert!(document.undo().unwrap());
    assert_eq!(document.pending_memory_entries(), entries);
    for offset in [4096, 4097] {
        document.read_at(at(offset), &mut byte).unwrap();
        assert_eq!(byte, [0x99]);
        assert!(document.is_byte_modified(at(offset)));
    }
    let mut steps = 0;
    while document.undo().unwrap() {
        assert!(document.pending_memory_entries() <= MEMORY);
        steps += 1;
    }
    assert!(steps > 1);
    assert_eq!(read_all(&mut document), original);
    assert!(!document.is_dirty());
    assert!(document.redo().unwrap());
    let mut first = original.clone();
    first[..2].copy_from_slice(b"ab");
    assert_eq!(read_all(&mut document), first);
    for _ in 1..steps {
        assert!(document.redo().unwrap());
    }
    assert_eq!(read_all(&mut document), moved);
    assert!(document.redo().unwrap());
    document.read_at(at(4096), &mut byte).unwrap();
    assert_eq!(byte[0], original[4096]);
}

/// Without a store, bulk overwrites keep the 1 MiB bound and its error.
#[test]
fn without_a_store_bulk_overwrites_keep_the_memory_bound() {
    let mut document = Document::new(MemorySource::new(vec![
        0;
        MAX_PENDING_BYTES + MAX_EDIT_BYTES
    ]));
    for start in (0..MAX_PENDING_BYTES).step_by(MAX_EDIT_BYTES) {
        document
            .overwrite_bulk(at(start), &[1; MAX_EDIT_BYTES])
            .unwrap();
    }
    let error = document
        .overwrite_bulk(at(MAX_PENDING_BYTES), &[1])
        .unwrap_err();
    assert!(matches!(
        error,
        Error::LimitExceeded {
            resource: "pending edited bytes",
            limit: MAX_PENDING_BYTES
        }
    ));
    assert_eq!(document.pending_memory_entries(), MAX_PENDING_BYTES);
    assert!(!document.has_spilled_edits());
}

/// A store can be replaced while it holds nothing, never while it does.
#[test]
fn a_store_is_replaced_only_while_empty() {
    let (mut document, _store) = spilling(source(256 * 1024));
    document
        .attach_spill(Box::new(SharedStore::default()), limits())
        .unwrap();
    spill_from(&mut document, 0, &[3; 4096]);
    assert!(matches!(
        document.attach_spill(Box::new(SharedStore::default()), limits()),
        Err(Error::Unavailable(STORE_IN_USE))
    ));
}
