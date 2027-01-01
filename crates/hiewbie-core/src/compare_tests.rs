use super::*;
use crate::MemorySource;

fn document(bytes: &[u8]) -> Document<MemorySource> {
    Document::new(MemorySource::new(bytes.to_vec()))
}

fn anchored(left: &[u8], right: &[u8], anchors: &[(u64, u64)]) -> Alignment {
    let mut alignment = Alignment::new(left.len() as u64, right.len() as u64);
    for &(left, right) in anchors {
        alignment.set(Anchor { left, right }).unwrap();
    }
    alignment
}

fn collect(mut scan: DifferenceScan, left: &[u8], right: &[u8], budget: usize) -> Vec<Difference> {
    let (mut left, mut right) = (document(left), document(right));
    let mut found = Vec::new();
    for _ in 0..10_000 {
        match scan.step(&mut left, &mut right, budget).unwrap() {
            DifferenceProgress::Found(difference) => found.push(difference),
            DifferenceProgress::Pending(_) => {}
            DifferenceProgress::Finished => return found,
        }
    }
    panic!("the scan does not end");
}

/// All differences. Both directions and all budgets have to agree.
fn differences(left: &[u8], right: &[u8], anchors: &[(u64, u64)]) -> Vec<Difference> {
    let alignment = anchored(left, right, anchors);
    let expected = collect(DifferenceScan::all(&alignment), left, right, 1);
    for budget in [2, 3, 7, MAX_READ_BYTES] {
        assert_eq!(
            collect(DifferenceScan::all(&alignment), left, right, budget),
            expected
        );
        let mut backward = collect(
            DifferenceScan::from(&alignment, Side::Left, u64::MAX, true),
            left,
            right,
            budget,
        );
        backward.reverse();
        assert_eq!(backward, expected, "backward with {budget}");
    }
    // The right file follows from the left one and the differences.
    let mut rebuilt: Vec<u8> = Vec::new();
    let mut at = 0;
    for difference in &expected {
        rebuilt.extend(&left[at as usize..difference.left as usize]);
        let bytes = difference.right as usize..(difference.right + difference.length) as usize;
        if difference.kind != PartKind::LeftOnly {
            rebuilt.extend(&right[bytes]);
        }
        at = difference.left;
        if difference.kind != PartKind::RightOnly {
            at += difference.length;
        }
    }
    rebuilt.extend(&left[at as usize..]);
    assert_eq!(rebuilt, right);
    expected
}

fn change(left: u64, right: u64, length: u64) -> Difference {
    Difference {
        kind: PartKind::Paired,
        left,
        right,
        length,
    }
}

fn only(kind: PartKind, left: u64, right: u64, length: u64) -> Difference {
    Difference {
        kind,
        left,
        right,
        length,
    }
}

use PartKind::{LeftOnly, RightOnly};

#[test]
fn files_without_anchors_are_compared_from_the_first_byte() {
    assert_eq!(differences(b"", b"", &[]), []);
    assert_eq!(differences(b"same", b"same", &[]), []);
    assert_eq!(
        differences(b"0123456789", b"0X2345678Y", &[]),
        [change(1, 1, 1), change(9, 9, 1)]
    );
    assert_eq!(
        differences(b"abc", b"abXYZ", &[]),
        [change(2, 2, 1), only(RightOnly, 3, 3, 2)]
    );
    assert_eq!(differences(b"abcde", b"ab", &[]), [only(LeftOnly, 2, 2, 3)]);
    assert_eq!(differences(b"", b"ab", &[]), [only(RightOnly, 0, 0, 2)]);
}

#[test]
fn an_anchor_pairs_bytes_at_other_offsets() {
    // Three bytes came in front.
    assert_eq!(
        differences(b"0123456789", b"+++0123456X89", &[(0, 3)]),
        [only(RightOnly, 0, 0, 3), change(7, 10, 1)]
    );
    // And three bytes went away.
    assert_eq!(
        differences(b"---0123456789", b"0123456789", &[(3, 0)]),
        [only(LeftOnly, 0, 0, 3)]
    );
    // An anchor behind the gap leaves the first bytes together.
    assert_eq!(
        differences(b"---0123456789", b"0123456789", &[(5, 2)]),
        [change(0, 0, 2), only(LeftOnly, 2, 2, 3)]
    );
    assert_eq!(
        differences(b"0123456789", b"01234++56789", &[(5, 7)]),
        [only(RightOnly, 5, 5, 2)]
    );
    // Bytes came in the middle: the second anchor stands behind them.
    assert_eq!(
        differences(b"0123456789", b"01234++56789", &[(0, 0), (5, 7)]),
        [only(RightOnly, 5, 5, 2)]
    );
    // Something else came instead of two bytes.
    assert_eq!(
        differences(b"01234ab789", b"01234WXYZ789", &[(0, 0), (7, 9)]),
        [change(5, 5, 2), only(RightOnly, 7, 7, 2)]
    );
    assert_eq!(
        differences(b"01234abcd789", b"01234XY789", &[(0, 0), (9, 7)]),
        [change(5, 5, 2), only(LeftOnly, 7, 7, 2)]
    );
}

#[test]
fn repeated_bytes_have_the_partner_that_the_anchor_says() {
    let (left, right) = (b"ABABABAB", b"ABABABABAB");
    assert_eq!(differences(left, right, &[]), [only(RightOnly, 8, 8, 2)]);
    assert_eq!(
        differences(left, right, &[(0, 2)]),
        [only(RightOnly, 0, 0, 2)]
    );
    assert_eq!(
        differences(left, right, &[(0, 0), (4, 6)]),
        [only(RightOnly, 4, 4, 2)]
    );
    assert_eq!(
        differences(left, right, &[(0, 1)])[0],
        only(RightOnly, 0, 0, 1)
    );
}

#[test]
fn anchors_keep_one_partner_for_each_byte() {
    let mut alignment = Alignment::new(100, 80);
    let anchor = |left, right| Anchor { left, right };
    alignment.set(anchor(50, 40)).unwrap();
    alignment.set(anchor(10, 5)).unwrap();
    alignment.set(anchor(70, 60)).unwrap();
    assert_eq!(
        alignment.anchors(),
        [anchor(10, 5), anchor(50, 40), anchor(70, 60)]
    );
    assert_eq!(alignment.partner(Side::Left, 12), 7);
    assert_eq!(alignment.partner(Side::Right, 7), 12);
    assert_eq!(alignment.partner(Side::Left, 3), 3);
    assert_eq!(alignment.partner(Side::Left, 7), 5);
    assert_eq!(alignment.partner(Side::Left, 99), 80);
    assert_eq!(alignment.partner(Side::Right, u64::MAX), 100);
    // 20 pairs with 55, so the partners of 50 and 70 cannot stay.
    alignment.set(anchor(20, 62)).unwrap();
    assert_eq!(alignment.anchors(), [anchor(10, 5), anchor(20, 62)]);
    // The same left offset again replaces its partner.
    alignment.set(anchor(20, 30)).unwrap();
    assert_eq!(alignment.anchors(), [anchor(10, 5), anchor(20, 30)]);
    for outside in [anchor(100, 0), anchor(0, 80), anchor(u64::MAX, u64::MAX)] {
        assert!(alignment.set(outside).is_err());
    }
    assert_eq!(alignment.anchors().len(), 2);

    // A shorter file keeps the anchors that it still has.
    assert_eq!(alignment.resize(100, 10), 1);
    assert_eq!(alignment.anchors(), [anchor(10, 5)]);
    let bytes: u64 = alignment
        .parts()
        .iter()
        .filter(|part| part.kind != LeftOnly)
        .map(|part| part.length)
        .sum();
    assert_eq!(bytes, 10);
    alignment.clear();
    assert_eq!(alignment.partner(Side::Left, 9), 9);
}

#[test]
fn next_and_previous_leave_the_difference_at_the_cursor() {
    let left = b"..XXX....Y.......";
    let right = b".................";
    let alignment = anchored(left, right, &[]);
    let first = |side, offset, backward| {
        let scan = DifferenceScan::from(&alignment, side, offset, backward);
        collect(scan, left, right, 4).first().copied()
    };
    assert_eq!(first(Side::Left, 0, false), Some(change(2, 2, 3)));
    // From inside, the rest of it comes first; the editor starts behind it.
    assert_eq!(first(Side::Right, 5, false), Some(change(9, 9, 1)));
    assert_eq!(first(Side::Left, 10, false), None);
    assert_eq!(first(Side::Left, 9, true), Some(change(2, 2, 3)));
    assert_eq!(first(Side::Right, 2, true), None);
}

#[test]
fn a_large_sparse_file_needs_no_memory_for_its_length() {
    struct Zeros(u64);
    impl ByteSource for Zeros {
        fn len(&self) -> u64 {
            self.0
        }
        fn read_at(&mut self, _: FileOffset, out: &mut [u8]) -> std::io::Result<usize> {
            out.fill(0);
            Ok(out.len())
        }
    }
    let length = 1 << 40;
    let alignment = Alignment::new(length, length);
    let mut left = Document::new(Zeros(length));
    let mut right = Document::new(Zeros(length));
    let mut scan = DifferenceScan::from(&alignment, Side::Left, length / 2, false);
    assert!(matches!(
        scan.step(&mut left, &mut right, usize::MAX).unwrap(),
        DifferenceProgress::Pending(at) if at == length / 2 + MAX_READ_BYTES as u64
    ));
}

#[test]
fn a_file_that_became_shorter_ends_the_scan_with_an_error() {
    let alignment = Alignment::new(100, 100);
    let mut scan = DifferenceScan::all(&alignment);
    let (mut left, mut right) = (document(&[0; 100]), document(&[0; 10]));
    assert!(matches!(
        scan.step(&mut left, &mut right, 64).unwrap(),
        DifferenceProgress::Pending(10)
    ));
    assert!(scan.step(&mut left, &mut right, 64).is_err());
}
