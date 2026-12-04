use std::ops::Range;

/// The file and virtual ranges are listed in the same mapping order.
/// Exclude every mapping connected to an invalid one in either domain.
/// Otherwise removing a mapping could make another claimant seem unique.
pub(super) fn connected_to_invalid(
    mapping_count: usize,
    file_ranges: impl Iterator<Item = Range<u64>>,
    virtual_ranges: impl Iterator<Item = Range<u64>>,
    mut pending: Vec<usize>,
) -> Vec<bool> {
    let mut neighbors = vec![Vec::new(); mapping_count];
    let mut spans = Vec::with_capacity(mapping_count);
    spans.extend(file_ranges.enumerate().filter(|(_, span)| !span.is_empty()));
    connect_overlapping_spans(&mut spans, &mut neighbors);
    spans.clear();
    spans.extend(
        virtual_ranges
            .enumerate()
            .filter(|(_, span)| !span.is_empty()),
    );
    connect_overlapping_spans(&mut spans, &mut neighbors);

    let mut excluded = vec![false; mapping_count];
    while let Some(index) = pending.pop() {
        if !std::mem::replace(&mut excluded[index], true) {
            pending.extend(neighbors[index].iter().copied());
        }
    }
    excluded
}

fn connect_overlapping_spans(spans: &mut [(usize, Range<u64>)], neighbors: &mut [Vec<usize>]) {
    spans.sort_unstable_by_key(|(_, span)| span.start);
    // One edge to the span with the farthest end preserves connectivity.
    let (mut end, mut tail) = (0, 0);
    for (index, span) in spans {
        if span.start < end {
            neighbors[*index].push(tail);
            neighbors[tail].push(*index);
        }
        if span.end > end {
            (end, tail) = (span.end, *index);
        }
    }
}
