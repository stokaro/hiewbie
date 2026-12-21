//! Logical offsets and history over both tiers of pending bytes.

use super::*;

fn state(document: &mut Document<MemorySource>, expected: &[u8]) {
    assert_eq!(document.len(), expected.len() as u64);
    assert!(document.pending_memory_entries() <= MEMORY);
    let bytes = read_all(document);
    if let Some(position) = bytes.iter().zip(expected).position(|(a, b)| a != b) {
        panic!(
            "offset {position}: got {}, expected {}",
            bytes[position], expected[position]
        );
    }
    assert_eq!(bytes.len(), expected.len());
}

#[test]
fn ordinary_overwrites_and_restores_cross_the_memory_limit() {
    let original = vec![0; MEMORY * 3];
    let (mut document, store) = spilling(original.clone());
    document.overwrite(at(0), &vec![1; MEMORY]).unwrap();
    assert_eq!(store.len(), 0);
    document.overwrite(at(MEMORY), &vec![2; MEMORY]).unwrap();
    assert!(document.has_spilled_edits());
    document.restore_byte(at(1)).unwrap();
    let mut model = original.clone();
    model[..MEMORY].fill(1);
    model[1] = 0;
    model[MEMORY..MEMORY * 2].fill(2);
    state(&mut document, &model);
    let size = store.len();
    for _ in 0..3 {
        assert!(document.undo().unwrap());
    }
    state(&mut document, &original);
    for _ in 0..3 {
        assert!(document.redo().unwrap());
    }
    state(&mut document, &model);
    assert_eq!(store.len(), size);
}

#[test]
fn hex_word_restore_reads_both_shifted_sources_and_undoes_in_one_step() {
    let mut model = vec![0; MEMORY + 4];
    model[MEMORY - 1..MEMORY + 2].copy_from_slice(b"ABC");
    let (mut document, store) = spilling(model.clone());
    document.overwrite(at(0), &vec![1; MEMORY]).unwrap();
    model[..MEMORY].fill(1);
    document.overwrite(at(MEMORY), b"xyz").unwrap();
    model[MEMORY..MEMORY + 3].copy_from_slice(b"xyz");
    assert!(document.has_spilled_edits());
    // One word now crosses two nonconsecutive source ranges. A pattern
    // covers the low byte, and a pending overwrite covers the high byte.
    document.delete(at(MEMORY), 1).unwrap();
    model.remove(MEMORY);
    let start = at(MEMORY - 1);
    document
        .stage_pattern(
            FileRange {
                offset: start,
                len: 1,
            },
            crate::BlockPattern::new(b"P").unwrap(),
        )
        .unwrap();
    model[MEMORY - 1] = b'P';
    state(&mut document, &model);
    let before = document.generation();
    document.restore_word(start).unwrap();
    assert_eq!(document.generation(), before + 1);
    let mut restored = model.clone();
    restored[MEMORY - 1..=MEMORY].copy_from_slice(b"AC");
    state(&mut document, &restored);
    let size = store.len();
    assert!(document.undo().unwrap());
    state(&mut document, &model);
    assert!(document.redo().unwrap());
    state(&mut document, &restored);
    assert_eq!(store.len(), size);
}

#[test]
fn reviewed_ranges_cross_the_bound_as_one_atomic_change() {
    let original = source(MEMORY * 3);
    let (mut document, store) = spilling(original.clone());
    let batch = [
        LiteralReplacement {
            offset: at(0),
            removed: 3,
            bytes: b"header".to_vec(),
        },
        LiteralReplacement {
            offset: at(5),
            removed: MEMORY as u64,
            bytes: vec![0xac; MEMORY],
        },
        LiteralReplacement {
            offset: at(MEMORY + 7),
            removed: MEMORY as u64,
            bytes: vec![0xfc; MEMORY],
        },
        LiteralReplacement {
            offset: at(2 * MEMORY + 9),
            removed: 2,
            bytes: Vec::new(),
        },
    ];
    let mut model = original.clone();
    for replacement in batch.iter().rev() {
        let start = replacement.offset.get() as usize;
        model.splice(
            start..start + replacement.removed as usize,
            replacement.bytes.iter().copied(),
        );
    }
    let revision = document.revision().unwrap();
    store.state().fail_past = Some(512);
    assert!(matches!(
        document.replace_many_literal(&batch),
        Err(Error::Io(_))
    ));
    assert!(revision.matches(&document));
    assert_eq!(store.len(), 0);
    state(&mut document, &original);
    store.state().fail_past = None;
    assert!(document.replace_many_literal(&batch).unwrap());
    state(&mut document, &model);
    assert!(document.undo().unwrap());
    state(&mut document, &original);
    assert!(!document.undo().unwrap());
    assert!(document.redo().unwrap());
    state(&mut document, &model);
}

#[test]
fn mixed_structural_edits_match_a_byte_model_in_both_directions() {
    let original = source(3 * MEMORY);
    let (mut document, store) = spilling(original.clone());
    let mut model = original.clone();
    let end = spill_from(&mut document, 0, &[0xee; 2048]);
    model[..end].fill(0xee);
    document.finish_bulk();
    let mut history = vec![original, model.clone()];
    let mut rng = Sequence(0xe10c_1b9f);
    for i in 0..144 {
        let generation = document.generation();
        let size = 1 + rng.below(127);
        let start = 1 + rng.below(end + 8192);
        let other = rng.below(end + 8192);
        let bytes = vec![rng.next() as u8; size];
        match i % 12 {
            0 => {
                document.insert(at(start), &bytes).unwrap();
                model.splice(start..start, bytes);
            }
            1 => {
                document.delete(at(start), size as u64).unwrap();
                model.drain(start..start + size);
            }
            2 => {
                document
                    .insert_fill(at(start), size as u64, bytes[0])
                    .unwrap();
                model.splice(start..start, bytes);
            }
            3 | 4 => {
                if i % 12 == 3 {
                    document.overwrite(at(start), &bytes).unwrap();
                } else {
                    document.overwrite_bulk(at(start), &bytes).unwrap();
                }
                model[start..start + size].copy_from_slice(&bytes);
            }
            5 => {
                let pattern = crate::BlockPattern::new(&[0x01, 0x02, 0xff]).unwrap();
                document
                    .stage_pattern(
                        FileRange {
                            offset: at(start),
                            len: size as u64,
                        },
                        pattern,
                    )
                    .unwrap();
                for (j, b) in model[start..start + size].iter_mut().enumerate() {
                    *b = [1, 2, 255][j % 3];
                }
            }
            _ => {
                let copy = i % 12 == 6 || i % 12 == 7;
                let insert = i % 12 == 6 || i % 12 == 8;
                let to = match i % 12 {
                    10 => start + size / 2,
                    11 => start.saturating_sub(size / 2),
                    _ => other,
                };
                let source = FileRange {
                    offset: at(start),
                    len: size as u64,
                };
                let transfer = if copy {
                    BlockTransfer::Copy
                } else {
                    BlockTransfer::Move
                };
                let placement = if insert {
                    BlockPlacement::Insert
                } else {
                    BlockPlacement::Overwrite
                };
                let result = document
                    .transfer_block(source, at(to), transfer, placement)
                    .unwrap();
                let snapshot = model[start..start + size].to_vec();
                if insert {
                    if copy {
                        model.splice(to..to, snapshot);
                    } else if !(start..=start + size).contains(&to) {
                        model.drain(start..start + size);
                        let placed = if start < to { to - size } else { to };
                        model.splice(placed..placed, snapshot);
                        assert_eq!(result, Some(at(placed)));
                    }
                } else {
                    model[to..to + size].copy_from_slice(&snapshot);
                    if !copy && to != start {
                        let vacated = if start < to {
                            start..(start + size).min(to)
                        } else {
                            start.max(to + size)..start + size
                        };
                        model.drain(vacated);
                    }
                }
            }
        }
        state(&mut document, &model);
        if generation != document.generation() {
            history.push(model.clone());
        }
    }
    let stored = store.len();
    for bytes in history.iter().rev().skip(1) {
        assert!(document.undo().unwrap());
        state(&mut document, bytes);
    }
    assert!(!document.undo().unwrap());
    for bytes in history.iter().skip(1) {
        assert!(document.redo().unwrap());
        state(&mut document, bytes);
    }
    assert!(!document.redo().unwrap());
    assert_eq!(store.len(), stored);
}
