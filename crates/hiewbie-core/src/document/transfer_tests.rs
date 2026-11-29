use super::*;
use crate::{BlockPlacement::*, BlockTransfer::*, formats::FileRange};

fn at(offset: u64) -> FileOffset {
    FileOffset::new(offset)
}

fn range(offset: u64, len: u64) -> FileRange {
    FileRange {
        offset: at(offset),
        len,
    }
}

fn bytes<S: ByteSource>(document: &mut Document<S>) -> Vec<u8> {
    let mut bytes = vec![0; document.len() as usize];
    document.read_at(at(0), &mut bytes).unwrap();
    bytes
}

#[test]
fn transfer_cannot_publish_after_a_new_document_revision() {
    let selected = MAX_READ_BYTES as u64 + 1;
    let mut document = Document::new(MemorySource::new(vec![0; selected as usize + 1]));
    let mut transfer = document
        .prepare_transfer(range(0, selected), at(selected + 1), Move, Insert)
        .unwrap()
        .unwrap();
    assert!(matches!(
        transfer.step(&mut document),
        Ok(TransferAdvance::Checking)
    ));
    assert_eq!(transfer.progress(), (MAX_READ_BYTES as u64, selected));
    assert!(!document.is_dirty());
    document.overwrite(at(selected), &[9]).unwrap();

    assert!(matches!(
        transfer.step(&mut document),
        Err(Error::Block("The document changed during block transfer")),
    ));
    assert_eq!(document.len(), selected + 1);
    let mut observed = [0];
    document.read_at(at(selected), &mut observed).unwrap();
    assert_eq!(observed, [9]);
    assert!(document.undo().unwrap());
    assert!(!document.is_dirty());
    assert!(!document.undo().unwrap());
}

#[test]
fn goldens_match_reference_placement_and_vacated_source() {
    for (transfer, placement, destination, final_offset, result) in [
        (Copy, Overwrite, 8, 8, &b"ABCDEFGHCDEL"[..]),
        (Copy, Overwrite, 3, 3, b"ABCCDEGHIJKL"),
        (Move, Overwrite, 8, 5, b"ABFGHCDEL"),
        (Move, Overwrite, 3, 2, b"ABCDEGHIJKL"),
        (Move, Overwrite, 0, 0, b"CDEFGHIJKL"),
        (Move, Overwrite, 5, 2, b"ABCDEIJKL"),
        (Copy, Insert, 8, 8, b"ABCDEFGHCDEIJKL"),
        (Move, Insert, 8, 5, b"ABFGHCDEIJKL"),
    ] {
        let base = b"ABCDEFGHIJKL";
        let mut doc = Document::new(MemorySource::new(base.to_vec()));
        let offset = doc
            .transfer_block(range(2, 3), at(destination), transfer, placement)
            .unwrap();
        assert_eq!(offset, Some(at(final_offset)));
        assert_eq!(
            bytes(&mut doc),
            result,
            "{transfer:?} {placement:?} {destination}"
        );
        assert!(doc.undo().unwrap());
        assert!(!doc.is_dirty());
        assert_eq!(bytes(&mut doc), base);
        assert!(!doc.undo().unwrap());
        assert!(doc.redo().unwrap());
        assert_eq!(bytes(&mut doc), result);
        doc.discard();
        assert_eq!(bytes(&mut doc), base);
    }
}

#[test]
fn all_overlap_relations_match_an_independent_byte_model() {
    const BASE: &[u8] = b"0a12a4a6";
    let mut seed = 0x8f2c_6035_u32;
    for start in 0..BASE.len() {
        for length in 1..=BASE.len() - start {
            let source = start..start + length;
            for dest in 0..=BASE.len() {
                for placement in [Insert, Overwrite] {
                    if placement == Overwrite && dest + length > BASE.len() {
                        continue;
                    }
                    for transfer in [Copy, Move] {
                        let generated = BASE
                            .iter()
                            .map(|base| {
                                // Vary data and sparse edits without a random dependency.
                                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                                base ^ (seed >> 29) as u8
                            })
                            .collect();
                        let mut doc = Document::new(MemorySource::new(generated));
                        doc.overwrite(at(2), b"XY").unwrap();
                        let baseline = bytes(&mut doc);
                        let payload = &baseline[source.clone()];
                        let expected: Vec<u8> = if placement == Insert {
                            (0..=baseline.len())
                                .flat_map(|i| {
                                    let prefix = if i == dest { payload } else { &[] };
                                    let byte = baseline
                                        .get(i)
                                        .copied()
                                        .filter(|_| transfer == Copy || !source.contains(&i));
                                    prefix.iter().copied().chain(byte)
                                })
                                .collect()
                        } else {
                            (0..baseline.len())
                                .filter_map(|i| {
                                    if (dest..dest + length).contains(&i) {
                                        Some(payload[i - dest])
                                    } else if transfer == Move && source.contains(&i) {
                                        None
                                    } else {
                                        Some(baseline[i])
                                    }
                                })
                                .collect()
                        };
                        let changed = doc
                            .transfer_block(
                                range(start as u64, length as u64),
                                at(dest as u64),
                                transfer,
                                placement,
                            )
                            .unwrap();
                        if changed.is_none() {
                            assert_eq!(expected, baseline);
                            assert_eq!(doc.generation(), 1);
                        } else {
                            assert_eq!(bytes(&mut doc), expected);
                            assert!(doc.undo().unwrap());
                            assert_eq!(bytes(&mut doc), baseline);
                            assert!(doc.redo().unwrap());
                            assert_eq!(bytes(&mut doc), expected);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn identical_copies_and_moves_preserve_redo_and_source_provenance() {
    let mut doc = Document::new(MemorySource::new(b"abcabc".to_vec()));
    doc.overwrite(at(1), b"Z").unwrap();
    assert!(doc.undo().unwrap());
    let version = doc.generation();
    assert_eq!(
        doc.transfer_block(range(0, 3), at(3), Copy, Overwrite)
            .unwrap(),
        None
    );
    assert_eq!(
        doc.transfer_block(range(0, 3), at(2), Move, Insert)
            .unwrap(),
        None
    );
    assert_eq!(
        doc.transfer_block(range(0, 3), at(0), Move, Overwrite)
            .unwrap(),
        None
    );
    assert_eq!(doc.generation(), version);
    assert!(doc.redo().unwrap());
    doc.transfer_block(range(0, 3), at(6), Copy, Insert)
        .unwrap();
    assert!(matches!(
        doc.restore_byte(at(7)),
        Err(Error::NoSourceOrigin)
    ));
    doc.transfer_block(range(0, 3), at(9), Move, Insert)
        .unwrap();
    assert_eq!(bytes(&mut doc), b"abcaZcaZc");
    doc.restore_byte(at(7)).unwrap();
    assert_eq!(bytes(&mut doc), b"abcaZcabc");
}

struct Sparse {
    len: u64,
    fault: Option<u64>,
}

impl ByteSource for Sparse {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        assert!(out.len() <= MAX_READ_BYTES);
        if self
            .fault
            .is_some_and(|at| offset.get() <= at && at - offset.get() < out.len() as u64)
        {
            return Err(io::Error::other("unreadable source"));
        }
        for (index, byte) in out.iter_mut().enumerate() {
            *byte = offset.get().wrapping_add(index as u64) as u8;
        }
        Ok(out.len())
    }
}

#[test]
fn large_cross_boundary_copy_retains_pieces_without_a_block_sized_buffer() {
    let start = (1u64 << 32) - 2;
    let length = 16 * 1024 * 1024;
    let mut doc = Document::new(Sparse {
        len: start + length,
        fault: None,
    });
    let destination = doc.len();
    assert_eq!(
        doc.transfer_block(range(start, length), at(destination), Copy, Insert)
            .unwrap(),
        Some(at(destination))
    );
    assert_eq!(doc.len(), destination + length);
    assert!(doc.history_bytes < 1024);
    assert_eq!(doc.layout.pieces.len(), 2);
    let mut sample = [0; 5];
    doc.read_at(at(destination), &mut sample).unwrap();
    assert_eq!(sample, [254, 255, 0, 1, 2]);
    assert!(doc.undo().unwrap());
    assert_eq!(doc.len(), destination);
    assert!(doc.redo().unwrap());
    assert_eq!(doc.len(), destination + length);
}

#[test]
fn copy_and_move_share_imported_bytes_and_restore_only_moved_provenance() {
    #[derive(Debug)]
    struct Imported;

    impl EditSnapshot for Imported {
        fn len(&self) -> u64 {
            3
        }

        fn read_exact_at(&self, offset: FileOffset, output: &mut [u8]) -> io::Result<()> {
            let at = offset.get() as usize;
            output.copy_from_slice(&b"XYZ"[at..at + output.len()]);
            Ok(())
        }
    }

    use crate::{
        BlockPlacement::{Insert, Overwrite},
        BlockTransfer::{Copy, Move},
    };
    let mut doc = Document::new(MemorySource::new(b"abcdef".to_vec()));
    doc.stage_snapshot(at(1), Arc::new(Imported), false)
        .unwrap();
    assert_eq!(bytes(&mut doc), b"aXYZef");
    doc.transfer_block(range(1, 3), at(3), Copy, Overwrite)
        .unwrap();
    assert_eq!(bytes(&mut doc), b"aXYXYZ");
    assert!(matches!(
        doc.restore_byte(at(3)),
        Err(Error::NoSourceOrigin)
    ));
    assert!(doc.undo().unwrap());
    assert_eq!(bytes(&mut doc), b"aXYZef");
    assert!(doc.redo().unwrap());
    assert_eq!(bytes(&mut doc), b"aXYXYZ");
    assert!(doc.undo().unwrap());
    assert_eq!(
        doc.transfer_block(range(1, 3), at(6), Move, Insert)
            .unwrap(),
        Some(at(3))
    );
    assert_eq!(bytes(&mut doc), b"aefXYZ");
    doc.restore_byte(at(3)).unwrap();
    assert_eq!(bytes(&mut doc), b"aefbYZ");
    assert!(doc.undo().unwrap());
    assert_eq!(bytes(&mut doc), b"aefXYZ");
    assert!(doc.undo().unwrap());
    assert_eq!(bytes(&mut doc), b"aXYZef");
}

#[test]
fn range_overflow_and_late_source_fault_leave_redo_intact() {
    let mut doc = Document::new(Sparse {
        len: u64::MAX,
        fault: Some(131_072),
    });
    doc.overwrite(at(2), b"Z").unwrap();
    assert!(doc.undo().unwrap());
    let version = doc.generation();
    assert!(matches!(
        doc.transfer_block(range(0, 1), at(u64::MAX), Copy, Insert),
        Err(Error::OutOfBounds { .. })
    ));
    assert!(matches!(
        doc.transfer_block(range(0, 3), at(u64::MAX - 2), Move, Overwrite),
        Err(Error::OutOfBounds { .. })
    ));
    assert!(matches!(
        doc.transfer_block(range(0, 131_073), at(500_000), Move, Insert),
        Err(Error::Io(_))
    ));
    assert_eq!(doc.len(), u64::MAX);
    assert_eq!(doc.generation(), version);
    assert!(!doc.is_dirty());
    assert!(doc.redo().unwrap());
    let mut byte = [0];
    doc.read_at(at(2), &mut byte).unwrap();
    assert_eq!(byte, *b"Z");
}

#[test]
fn full_history_rejects_the_whole_transfer() {
    let mut doc = Document::new(MemorySource::new(b"abcdefghijkl".to_vec()));
    for index in 0..MAX_HISTORY_ENTRIES {
        doc.overwrite(at(0), &[if index % 2 == 0 { b'Q' } else { b'q' }])
            .unwrap();
    }
    let before = bytes(&mut doc);
    let version = doc.generation();
    assert!(matches!(
        doc.transfer_block(range(2, 3), at(8), Move, Insert),
        Err(Error::LimitExceeded {
            resource: "undo/redo command count",
            ..
        })
    ));
    assert_eq!(bytes(&mut doc), before);
    assert_eq!(doc.generation(), version);
    assert!(doc.undo().unwrap());
    assert!(doc.redo().unwrap());
    assert_eq!(bytes(&mut doc), before);
}

#[test]
fn filled_block_copy_preserves_phase_and_move_preserves_provenance() {
    for transfer in [Copy, Move] {
        let mut doc = Document::new(MemorySource::new(b"0123456789".to_vec()));
        let pattern = crate::BlockPattern::new(b"ABC").unwrap();
        doc.stage_pattern(range(2, 4), pattern).unwrap();
        let destination = doc
            .transfer_block(range(3, 2), at(8), transfer, Insert)
            .unwrap()
            .unwrap();
        let mut moved_bytes = [0; 2];
        doc.read_at(destination, &mut moved_bytes).unwrap();
        assert_eq!(&moved_bytes, b"BC");
        match transfer {
            Copy => {
                assert!(matches!(
                    doc.restore_byte(destination),
                    Err(Error::NoSourceOrigin)
                ));
                doc.restore_byte(at(3)).unwrap();
                doc.read_at(destination, &mut moved_bytes).unwrap();
                assert_eq!(&moved_bytes, b"BC");
            }
            Move => {
                doc.restore_byte(destination).unwrap();
                doc.read_at(destination, &mut moved_bytes).unwrap();
                assert_eq!(&moved_bytes, b"3C");
            }
        }
    }
}
