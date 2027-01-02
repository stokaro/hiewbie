use super::*;
use crate::MemorySource;
use crate::compare::{DifferenceProgress, DifferenceScan, PartKind};

fn document(bytes: &[u8]) -> Document<MemorySource> {
    Document::new(MemorySource::new(bytes.to_vec()))
}

/// Bytes without repeated blocks.
fn noise(seed: u64, length: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(MULTIPLIER) | 1;
    let bytes = std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) as u8
    });
    bytes.take(length).collect()
}

/// The kind of a difference, both offsets and the length.
type Found = (PartKind, u64, u64, u64);

/// The anchors and the differences that they leave. All budgets have to agree.
fn aligned(
    left: &[u8],
    right: &[u8],
    given: &[(u64, u64)],
) -> (Aligned, Vec<(u64, u64)>, Vec<Found>) {
    let mut start = Alignment::new(left.len() as u64, right.len() as u64);
    for &(left, right) in given {
        start.set(Anchor { left, right }).unwrap();
    }
    let (mut a, mut b) = (document(left), document(right));
    let run = |a: &mut Document<_>, b: &mut Document<_>, budget| {
        let mut search = AnchorSearch::new(&start);
        let mut before = 0;
        for _ in 0..200_000 {
            match search.step(a, b, budget).unwrap() {
                AlignProgress::Pending { done, total } => {
                    assert!(before <= done && done <= total, "{before} {done} {total}");
                    before = done;
                }
                AlignProgress::Finished(result) => return (result, search.into_alignment()),
            }
        }
        panic!("the search does not end");
    };
    let (result, alignment) = run(&mut a, &mut b, MAX_READ_BYTES);
    assert_eq!(run(&mut a, &mut b, 1), (result, alignment.clone()));
    let mut differences = Vec::new();
    let mut scan = DifferenceScan::all(&alignment);
    loop {
        match scan.step(&mut a, &mut b, MAX_READ_BYTES).unwrap() {
            DifferenceProgress::Found(found) => {
                differences.push((found.kind, found.left, found.right, found.length));
            }
            DifferenceProgress::Pending(_) => {}
            DifferenceProgress::Finished => break,
        }
    }
    let anchors = alignment.anchors().iter();
    let anchors = anchors.map(|anchor| (anchor.left, anchor.right)).collect();
    (result, anchors, differences)
}

const fn found(anchors: usize, unclear: usize) -> Aligned {
    Aligned { anchors, unclear }
}

#[test]
fn one_insertion_is_found_at_the_start_in_the_middle_and_at_the_end() {
    let left = noise(1, 3584);
    for (at, anchors) in [(0, vec![(0, 32)]), (512, vec![(512, 544)]), (3584, vec![])] {
        let mut right = left.clone();
        right.splice(at..at, noise(2, 32));
        let insertion = (PartKind::RightOnly, at as u64, at as u64, 32);
        assert_eq!(
            aligned(&left, &right, &[]),
            (found(anchors.len(), 0), anchors, vec![insertion]),
            "{at}"
        );
        // The same bytes are a deletion from the other side.
        let (result, _, differences) = aligned(&right, &left, &[]);
        assert_eq!(result.unclear, 0);
        assert_eq!(
            differences,
            [(PartKind::LeftOnly, at as u64, at as u64, 32)]
        );
    }
}

#[test]
fn several_places_and_a_changed_byte_keep_their_exact_offsets() {
    let left = noise(3, 20_000);
    let mut right = left.clone();
    right[15_000] ^= 0xFF;
    right.drain(10_000..10_040);
    right.splice(4000..4000, noise(4, 300));
    right[100] ^= 1;
    let (result, anchors, differences) = aligned(&left, &right, &[]);
    assert_eq!((result.anchors, result.unclear), (2, 0));
    assert_eq!(anchors, [(4000, 4300), (10_040, 10_300)]);
    assert_eq!(
        differences,
        [
            (PartKind::Paired, 100, 100, 1),
            (PartKind::RightOnly, 4000, 4000, 300),
            (PartKind::LeftOnly, 10_000, 10_300, 40),
            (PartKind::Paired, 15_000, 15_260, 1),
        ]
    );
}

#[test]
fn a_moved_block_leaves_the_longer_way_and_repeated_bytes_are_no_anchor() {
    let (a, b, c) = (noise(5, 4000), noise(6, 600), noise(7, 4000));
    let left = [&a[..], &b, &c].concat();
    let right = [&a[..], &c, &b].concat();
    let (result, anchors, differences) = aligned(&left, &right, &[]);
    assert_eq!((result, anchors), (found(1, 0), vec![(4600, 4000)]));
    assert_eq!(
        differences,
        [
            (PartKind::LeftOnly, 4000, 4000, 600),
            (PartKind::RightOnly, 8600, 8000, 600),
        ]
    );

    // The longer run of zeros is one insertion, wherever it began.
    let left = [&a[..], &[0; 2000], &c].concat();
    let right = [&a[..], &[0; 2500], &c].concat();
    let (result, _, differences) = aligned(&left, &right, &[]);
    assert_eq!(result, found(1, 0));
    assert_eq!(differences.len(), 1);
    assert_eq!(
        (differences[0].0, differences[0].3),
        (PartKind::RightOnly, 500)
    );

    // A table of equal records says nothing about its own place.
    let left = noise(8, 48).repeat(100);
    let right = noise(8, 48).repeat(120);
    let (result, anchors, _) = aligned(&left, &right, &[]);
    assert_eq!((result, anchors), (found(0, 0), vec![]));
}

#[test]
fn files_with_nothing_in_common_get_no_anchor() {
    let (left, right) = (noise(9, 50_000), noise(10, 40_000));
    assert_eq!(aligned(&left, &right, &[]).0, found(0, 1));
    assert_eq!(aligned(&left, &[], &[]).0, found(0, 0));
    assert_eq!(aligned(&[], &[], &[]).0, found(0, 0));
    assert_eq!(aligned(&left[..5], &right[..7], &[]).0, found(0, 0));
}

#[test]
fn a_place_with_other_bytes_of_another_length_is_counted() {
    let (a, c) = (noise(11, 4000), noise(12, 4000));
    let left = [&a[..], &noise(13, 500), &c].concat();
    let right = [&a[..], &noise(14, 700), &c].concat();
    let (result, anchors, _) = aligned(&left, &right, &[]);
    assert_eq!((result, anchors), (found(1, 1), vec![(4500, 4700)]));
}

#[test]
fn anchors_of_the_user_stay_as_they_are() {
    let left = noise(15, 9000);
    let mut right = left.clone();
    right.splice(6000..6000, noise(16, 50));
    right.splice(2000..2000, noise(17, 50));
    // This one is wrong on purpose, and the matches across it are not used.
    let (_, anchors, _) = aligned(&left, &right, &[(4000, 4010)]);
    assert!(anchors.contains(&(4000, 4010)), "{anchors:?}");
    assert!(anchors.contains(&(6000, 6100)), "{anchors:?}");
    // A right one gets the others around it.
    let (result, anchors, _) = aligned(&left, &right, &[(4000, 4050)]);
    assert_eq!(anchors, [(2000, 2050), (4000, 4050), (6000, 6100)]);
    assert_eq!(result.anchors, 2);
}

#[test]
fn the_index_has_a_limit_for_every_size() {
    for (length, block) in [
        (0, 16),
        (MAX_BLOCKS * 16, 16),
        (MAX_BLOCKS * 16 + 1, 32),
        (1 << 40, 1 << 21),
    ] {
        assert_eq!(AnchorSearch::new(&Alignment::new(1, length)).block, block);
    }
}
