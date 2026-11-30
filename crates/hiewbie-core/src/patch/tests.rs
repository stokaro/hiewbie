use std::{cell::Cell, io, rc::Rc};

use serde_json::Value;

use super::*;
use crate::{BlockPattern, BlockPlacement, BlockTransfer, MemorySource};

fn at(value: u64) -> FileOffset {
    FileOffset::new(value)
}

fn range(offset: u64, len: u64) -> FileRange {
    FileRange {
        offset: at(offset),
        len,
    }
}

fn encode<S: ByteSource>(document: &mut Document<S>) -> Vec<u8> {
    let mut encoder = PatchEncoder::new(PatchPlan::new(document).unwrap());
    let mut output = Vec::new();
    let (mut previous, total) = encoder.work_progress();
    assert_eq!(previous, 0);
    loop {
        let result = encoder.step(document, &mut output).unwrap();
        let (processed, current_total) = encoder.work_progress();
        assert_eq!(current_total, total);
        assert!(processed >= previous && processed <= total);
        assert!(processed - previous <= MAX_READ_BYTES as u128);
        previous = processed;
        if result == PatchProgress::Complete {
            assert_eq!(processed, total);
            break;
        }
    }
    let length = output.len();
    assert_eq!(
        encoder.step(document, &mut output).unwrap(),
        PatchProgress::Complete
    );
    assert_eq!(
        output.len(),
        length,
        "completed export must not duplicate its footer"
    );
    output
}

fn records(encoded: &[u8]) -> Vec<Value> {
    std::str::from_utf8(encoded)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

// This tiny consumer independently reconstructs coordinates and byte strings;
// it does not use the plan's layout/provenance implementation.
fn reconstruct(source: &[u8], encoded: &[u8]) -> Vec<u8> {
    let lines = records(encoded);
    let header = &lines[0];
    assert_eq!(header["type"], "header");
    assert_eq!(header["format"], "hiewbie-patch");
    assert_eq!(header["version"], 1);
    assert_eq!(header["source_length"], source.len());
    assert_eq!(header["source_sha256"], hex(&Sha256::digest(source)));
    let mut output = Vec::new();
    let mut source_position = 0;
    let mut target_end = 0;
    let mut ranges = 0;
    for line in &lines[1..lines.len() - 1] {
        if line["type"] == "range" {
            assert_eq!(output.len(), target_end);
            let source_start = line["source_offset"].as_u64().unwrap() as usize;
            let source_end = source_start + line["source_length"].as_u64().unwrap() as usize;
            output.extend_from_slice(&source[source_position..source_start]);
            assert_eq!(output.len() as u64, line["target_offset"].as_u64().unwrap());
            assert_eq!(
                line["source_sha256"],
                hex(&Sha256::digest(&source[source_start..source_end]))
            );
            target_end = output.len() + line["target_length"].as_u64().unwrap() as usize;
            source_position = source_end;
            ranges += 1;
        } else {
            assert_eq!(line["type"], "data");
            assert_eq!(output.len() as u64, line["target_offset"].as_u64().unwrap());
            let text = line["hex"].as_str().unwrap();
            assert!(text.len() <= 2 * MAX_READ_BYTES);
            assert_eq!(text.len() % 2, 0);
            for offset in (0..text.len()).step_by(2) {
                output.push(u8::from_str_radix(&text[offset..offset + 2], 16).unwrap());
            }
            assert!(output.len() <= target_end);
        }
    }
    assert_eq!(output.len(), target_end);
    output.extend_from_slice(&source[source_position..]);
    assert_eq!(header["target_length"], output.len());
    let footer = lines.last().unwrap();
    assert_eq!(footer["type"], "end");
    assert_eq!(footer["ranges"], ranges);
    assert_eq!(footer["target_sha256"], hex(&Sha256::digest(&output)));
    output
}

fn logical(document: &mut Document<MemorySource>) -> Vec<u8> {
    let mut output = Vec::new();
    let mut buffer = vec![0; MAX_READ_BYTES];
    while (output.len() as u64) < document.len() {
        let count = document
            .read_at(at(output.len() as u64), &mut buffer)
            .unwrap();
        output.extend_from_slice(&buffer[..count]);
    }
    output
}

#[test]
fn one_byte_patch_has_exact_ranges_hashes_and_only_replacement_data() {
    let mut doc = Document::new(MemorySource::new(b"abcd".to_vec()));
    doc.overwrite(at(1), b"Z").unwrap();
    let plan = PatchPlan::new(&doc).unwrap();
    assert_eq!(plan.generation(), 1);
    assert_eq!(
        plan.ranges(),
        &[PatchRange {
            original: range(1, 1),
            current: range(1, 1)
        }]
    );
    let encoded = encode(&mut doc);
    assert_eq!(encoded, encode(&mut doc));
    let lines = records(&encoded);
    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines[0]["source_sha256"],
        "88d4266fd4e6338d13b845fcf289579d209c897823b9217da3e161936f031589"
    );
    assert_eq!(
        lines[2],
        serde_json::json!({"type":"data","target_offset":1,"hex":"5a"})
    );
    assert_eq!(reconstruct(b"abcd", &encoded), b"aZcd");
    assert_eq!(doc.generation(), 1);
    assert!(doc.undo().unwrap());
    assert_eq!(logical(&mut doc), b"abcd");
    assert!(!doc.undo().unwrap());
    assert!(doc.redo().unwrap());
    assert_eq!(logical(&mut doc), b"aZcd");
}

#[test]
fn structural_edits_use_absolute_original_and_target_coordinates() {
    let source = b"0123456789abcdef";
    let mut doc = Document::new(MemorySource::new(source.to_vec()));
    doc.overwrite(at(3), b"X").unwrap();
    doc.insert(at(2), b"AB").unwrap();
    doc.delete(at(9), 3).unwrap();
    doc.truncate(at(12)).unwrap();
    assert_eq!(logical(&mut doc), b"01AB2X456abc");
    let plan = PatchPlan::new(&doc).unwrap();
    assert_eq!(
        plan.ranges(),
        &[
            PatchRange {
                original: range(2, 0),
                current: range(2, 2)
            },
            PatchRange {
                original: range(3, 1),
                current: range(5, 1)
            },
            PatchRange {
                original: range(7, 3),
                current: range(9, 0)
            },
            PatchRange {
                original: range(13, 3),
                current: range(12, 0)
            },
        ]
    );
    let expected = logical(&mut doc);
    let encoded = encode(&mut doc);
    assert_eq!(reconstruct(source, &encoded), expected);
}

#[test]
fn all_copy_and_move_overlap_relations_round_trip_with_sparse_edits() {
    let base = b"01234567";
    for start in 0..base.len() {
        for length in 1..=base.len() - start {
            for dest in 0..=base.len() {
                for placement in [BlockPlacement::Insert, BlockPlacement::Overwrite] {
                    if placement == BlockPlacement::Overwrite && dest + length > base.len() {
                        continue;
                    }
                    for transfer in [BlockTransfer::Copy, BlockTransfer::Move] {
                        let mut doc = Document::new(MemorySource::new(base.to_vec()));
                        doc.overwrite(at(2), b"xy").unwrap();
                        doc.transfer_block(
                            range(start as u64, length as u64),
                            at(dest as u64),
                            transfer,
                            placement,
                        )
                        .unwrap();
                        let expected = logical(&mut doc);
                        assert_eq!(
                            reconstruct(base, &encode(&mut doc)),
                            expected,
                            "{transfer:?} {placement:?} {start}..{} -> {dest}",
                            start + length
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn patterns_empty_files_whole_deletion_and_large_replacements_round_trip() {
    for source in [vec![], b"old source".to_vec()] {
        let mut doc = Document::new(MemorySource::new(source.clone()));
        assert_eq!(reconstruct(&source, &encode(&mut doc)), source);
        doc.delete(at(0), doc.len()).unwrap();
        assert_eq!(reconstruct(&source, &encode(&mut doc)), b"");
        doc.insert_fill(at(0), MAX_READ_BYTES as u64 + 3, 0xa5)
            .unwrap();
        doc.stage_pattern(
            range(2, MAX_READ_BYTES as u64),
            BlockPattern::new(&[1, 2, 3]).unwrap(),
        )
        .unwrap();
        let expected = logical(&mut doc);
        assert_eq!(reconstruct(&source, &encode(&mut doc)), expected);
    }
}

#[test]
fn stale_generation_rebase_and_same_generation_other_document_are_rejected() {
    let mut doc = Document::new(MemorySource::new(b"abcd".to_vec()));
    doc.overwrite(at(1), b"X").unwrap();
    let plan = PatchPlan::new(&doc).unwrap();
    let mut other = Document::new(MemorySource::new(b"abcd".to_vec()));
    other.overwrite(at(1), b"Y").unwrap();
    assert!(plan.validate(&other).is_err());
    let mut encoder = PatchEncoder::new(plan.clone());
    let mut output = Vec::new();
    encoder.step(&mut doc, &mut output).unwrap();
    let prefix = output.clone();
    doc.overwrite(at(2), b"Z").unwrap();
    assert!(encoder.step(&mut doc, &mut output).is_err());
    assert_eq!(prefix, output);
    assert!(plan.validate(&doc).is_err());
    let plan = PatchPlan::new(&doc).unwrap();
    doc.rebase(MemorySource::new(b"aXZd".to_vec()));
    assert!(plan.validate(&doc).is_err());
    let plan = PatchPlan::new(&doc).unwrap();
    doc.discard();
    assert_eq!(doc.generation(), plan.generation());
    assert!(
        plan.validate(&doc).is_err(),
        "layout replacement invalidates even an unchanged generation"
    );
}

struct Sparse {
    len: u64,
    max_read: Rc<Cell<usize>>,
    read_bytes: Rc<Cell<u64>>,
    fail: Rc<Cell<bool>>,
    short: bool,
}

impl ByteSource for Sparse {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        self.max_read.set(self.max_read.get().max(out.len()));
        if self.fail.get() {
            return Err(io::Error::other("injected source failure"));
        }
        let count = if self.short {
            out.len().min(7)
        } else {
            out.len()
        };
        for (i, byte) in out[..count].iter_mut().enumerate() {
            *byte = (offset.get().wrapping_add(i as u64) % 251) as u8;
        }
        self.read_bytes.set(self.read_bytes.get() + count as u64);
        Ok(count)
    }
}

struct SparseFixture {
    doc: Document<Sparse>,
    max_read: Rc<Cell<usize>>,
    read_bytes: Rc<Cell<u64>>,
    fail: Rc<Cell<bool>>,
}

fn sparse(len: u64, short: bool) -> SparseFixture {
    let max_read = Rc::new(Cell::new(0));
    let read_bytes = Rc::new(Cell::new(0));
    let fail = Rc::new(Cell::new(false));
    let doc = Document::new(Sparse {
        len,
        max_read: Rc::clone(&max_read),
        read_bytes: Rc::clone(&read_bytes),
        fail: Rc::clone(&fail),
        short,
    });
    SparseFixture {
        doc,
        max_read,
        read_bytes,
        fail,
    }
}

#[test]
fn source_and_target_beyond_four_gib_have_bounded_cancellable_steps() {
    let length = (1_u64 << 32) + 17;
    let SparseFixture {
        mut doc,
        max_read,
        read_bytes,
        ..
    } = sparse(length, false);
    doc.overwrite(at(length - 1), &[0xee]).unwrap();
    doc.insert_fill(at(3), (1_u64 << 32) + 1, 0xaa).unwrap();
    let generation = doc.generation();
    let plan = PatchPlan::new(&doc).unwrap();
    assert_eq!(plan.source_len(), length);
    assert_eq!(plan.target_len(), length + (1_u64 << 32) + 1);
    assert_eq!(plan.ranges().len(), 2);
    assert_eq!(plan.ranges()[1].original.offset.get(), length - 1);
    let mut encoder = PatchEncoder::new(plan);
    let mut output = Vec::new();
    for n in 1..=3 {
        let before = read_bytes.get();
        assert_eq!(
            encoder.step(&mut doc, &mut output).unwrap(),
            progress(PatchStage::SourceHash, n * MAX_READ_BYTES as u64, length)
        );
        assert!(read_bytes.get() - before <= MAX_READ_BYTES as u64);
    }
    assert!(
        output.is_empty(),
        "header must await the complete source hash"
    );
    drop(encoder);
    assert_eq!(max_read.get(), MAX_READ_BYTES);
    assert_eq!(doc.generation(), generation);
    assert!(doc.undo().unwrap());
    assert!(doc.undo().unwrap());
    assert!(!doc.is_dirty());
}

#[test]
fn short_reads_are_completed_and_source_or_writer_faults_poison_export() {
    let SparseFixture {
        mut doc,
        max_read,
        fail,
        ..
    } = sparse(100, true);
    doc.overwrite(at(15), b"Z").unwrap();
    let source: Vec<u8> = (0..100).collect();
    let result = reconstruct(&source, &encode(&mut doc));
    assert_eq!(result[15], b'Z');
    assert!(max_read.get() <= MAX_READ_BYTES);

    let mut encoder = PatchEncoder::new(PatchPlan::new(&doc).unwrap());
    let mut out = Vec::new();
    fail.set(true);
    assert!(encoder.step(&mut doc, &mut out).is_err());
    fail.set(false);
    assert!(encoder.step(&mut doc, &mut out).is_err());
    assert!(out.is_empty());
    assert_eq!(doc.generation(), 1);

    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("disk full"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut encoder = PatchEncoder::new(PatchPlan::new(&doc).unwrap());
    assert!(encoder.step(&mut doc, &mut Broken).is_err());
    assert!(encoder.step(&mut doc, &mut out).is_err());
    assert_eq!(doc.generation(), 1);
    assert!(doc.undo().unwrap());
}

#[test]
fn planning_near_u64_limit_does_not_overflow_intermediate_address_sums() {
    let SparseFixture { mut doc, .. } = sparse(u64::MAX, false);
    doc.delete(at(0), 1).unwrap();
    doc.overwrite(at(u64::MAX - 2), &[0xff]).unwrap();
    let plan = PatchPlan::new(&doc).unwrap();
    assert_eq!(
        plan.ranges(),
        &[
            PatchRange {
                original: range(0, 1),
                current: range(0, 0)
            },
            PatchRange {
                original: range(u64::MAX - 1, 1),
                current: range(u64::MAX - 2, 1)
            },
        ]
    );
    let mut encoder = PatchEncoder::new(plan);
    let total = 2 * u128::from(u64::MAX) + 2;
    assert_eq!(encoder.work_progress(), (0, total));
    assert!(matches!(
        encoder.step(&mut doc, &mut io::sink()).unwrap(),
        PatchProgress::Progress {
            stage: PatchStage::SourceHash,
            ..
        }
    ));
    assert_eq!(encoder.work_progress(), (MAX_READ_BYTES as u128, total));
}

#[test]
fn moving_the_last_byte_to_start_does_not_export_the_unchanged_file() {
    let length = (1_u64 << 32) + 17;
    let SparseFixture { mut doc, .. } = sparse(length, false);
    doc.transfer_block(
        range(length - 1, 1),
        at(0),
        BlockTransfer::Move,
        BlockPlacement::Insert,
    )
    .unwrap();
    let plan = PatchPlan::new(&doc).unwrap();
    assert_eq!(
        plan.ranges(),
        &[
            PatchRange {
                original: range(0, 0),
                current: range(0, 1)
            },
            PatchRange {
                original: range(length - 1, 1),
                current: range(length, 0)
            },
        ]
    );
    assert_eq!(
        plan.ranges()
            .iter()
            .map(|range| range.current.len)
            .sum::<u64>(),
        1
    );
}

#[test]
fn source_reads_remain_in_original_domain_and_enforce_limits() {
    let mut doc = Document::new(MemorySource::new(b"abcd".to_vec()));
    doc.delete(at(0), 4).unwrap();
    let mut buffer = [0; 4];
    assert_eq!(doc.read_source_at(at(0), &mut buffer).unwrap(), 4);
    assert_eq!(&buffer, b"abcd");
    assert_eq!(doc.read_source_at(at(4), &mut buffer).unwrap(), 0);
    assert!(doc.read_source_at(at(5), &mut buffer).is_err());
    assert!(
        doc.read_source_at(at(0), &mut vec![0; MAX_READ_BYTES + 1])
            .is_err()
    );
}

#[test]
fn excessive_disjoint_ranges_fail_before_export_without_mutation() {
    let mut doc = Document::new(MemorySource::new(vec![0; 2 * (MAX_PATCH_RANGES + 1)]));
    // Build the allowed sparse overlay using bounded writes; it remains below
    // the existing pending/history budgets while exceeding this export limit.
    let mut bytes = vec![0; MAX_READ_BYTES];
    for byte in bytes.iter_mut().step_by(2) {
        *byte = 1;
    }
    doc.overwrite(at(0), &bytes).unwrap();
    doc.overwrite(at(MAX_READ_BYTES as u64), &bytes).unwrap();
    doc.overwrite(at((2 * MAX_READ_BYTES) as u64), &[1])
        .unwrap();
    let generation = doc.generation();
    assert!(matches!(
        PatchPlan::new(&doc),
        Err(Error::LimitExceeded {
            resource: "patch ranges",
            limit: MAX_PATCH_RANGES
        })
    ));
    assert_eq!(doc.generation(), generation);
    assert!(doc.undo().unwrap());
    assert_eq!(
        PatchPlan::new(&doc).unwrap().ranges().len(),
        MAX_PATCH_RANGES
    );
}
