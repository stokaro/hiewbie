//! Ranges that an extension reported, and which of them describes a byte.

use std::collections::{BTreeMap, BTreeSet};

use crate::annotations::{MAX_ANNOTATIONS, MAX_COLOR_MARKS, MarkColor};
use crate::formats::FileRange;
use crate::{DocumentRevision, FileOffset};

/// The most marks one extension may show: as many as it could keep, a name or
/// comment for every annotation and every colored range a HEM module gives.
pub(super) const MAX_EXTENSION_MARKS: usize = MAX_ANNOTATIONS + MAX_COLOR_MARKS;

/// A range an extension reported and what it says about it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExtensionMark {
    pub range: FileRange,
    /// What the extension says about the range. A HEM module's colored range
    /// has no label, only a color.
    pub label: String,
    /// The label is a name for the first byte and not a remark about the range.
    pub is_name: bool,
    /// The color of the range. Without one it is only underlined.
    pub color: Option<MarkColor>,
}

/// Findings of one extension run, bound to the revision it analyzed. They
/// belong to the extension and stay apart from the user's annotations.
#[derive(Clone, Debug)]
pub(super) struct ExtensionMarks {
    pub(super) owner: String,
    pub(super) revision: DocumentRevision,
    pub(super) marks: Vec<ExtensionMark>,
    /// From each offset on, up to the next one, the mark with a label that
    /// describes the bytes. Every byte on the screen looks here, several times
    /// a frame.
    closest: Vec<(u64, Option<usize>)>,
    /// The same for the marks with a color. A HEM module colors ranges
    /// without a label and names single bytes inside them.
    colored: Vec<(u64, Option<usize>)>,
}

impl ExtensionMarks {
    /// The caller has checked that every range is in the file.
    pub(super) fn new(owner: &str, revision: DocumentRevision, marks: Vec<ExtensionMark>) -> Self {
        Self {
            owner: owner.into(),
            revision,
            closest: closest(&marks, |mark| !mark.label.is_empty()),
            colored: closest(&marks, |mark| mark.color.is_some()),
            marks,
        }
    }

    /// The shortest mark with a label over this byte, and the first one of
    /// that length.
    pub(super) fn at(&self, offset: FileOffset) -> Option<&ExtensionMark> {
        self.find(&self.closest, offset)
    }

    /// The shortest mark with a color over this byte.
    pub(super) fn colored_at(&self, offset: FileOffset) -> Option<&ExtensionMark> {
        self.find(&self.colored, offset)
    }

    fn find(&self, index: &[(u64, Option<usize>)], offset: FileOffset) -> Option<&ExtensionMark> {
        let next = index.partition_point(|&(start, _)| start <= offset.get());
        let (_, index) = index[..next].last()?;
        self.marks.get((*index)?)
    }
}

fn closest(
    marks: &[ExtensionMark],
    included: impl Fn(&ExtensionMark) -> bool,
) -> Vec<(u64, Option<usize>)> {
    // At each place where a mark starts or ends, the ones that do.
    let mut changes: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (index, mark) in marks.iter().enumerate().filter(|(_, mark)| included(mark)) {
        let start = mark.range.offset.get();
        for place in [start, start.saturating_add(mark.range.len)] {
            changes.entry(place).or_default().push(index);
        }
    }
    let mut covering = BTreeSet::new();
    let mut closest: Vec<(u64, Option<usize>)> = Vec::with_capacity(changes.len());
    for (place, indexes) in changes {
        for index in indexes {
            let mark = (marks[index].range.len, index);
            if !covering.remove(&mark) {
                covering.insert(mark);
            }
        }
        let shortest = covering.first().map(|&(_, index)| index);
        if closest.last().and_then(|&(_, index)| index) != shortest {
            closest.push((place, shortest));
        }
    }
    closest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortest_mark_describes_each_byte() {
        // Small pseudorandom ranges that overlap, touch and repeat.
        let mut state = 0x9e37_79b9_u64;
        let mut next = |limit: u64| {
            state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(11);
            (state >> 33) % limit
        };
        for count in [0, 1, 2, 3, 5, 8, 40] {
            for _ in 0..200 {
                let marks: Vec<_> = (0..count)
                    .map(|index| ExtensionMark {
                        range: FileRange {
                            offset: FileOffset::new(next(60)),
                            len: 1 + next(12),
                        },
                        label: index.to_string(),
                        is_name: false,
                        color: None,
                    })
                    .collect();
                let index = closest(&marks, |_| true);
                for byte in 0..80 {
                    let expected = marks
                        .iter()
                        .enumerate()
                        .filter(|(_, mark)| mark.range.contains(FileOffset::new(byte)))
                        .min_by_key(|(_, mark)| mark.range.len)
                        .map(|(index, _)| index);
                    let place = index.partition_point(|&(start, _)| start <= byte);
                    let found = index[..place].last().and_then(|&(_, index)| index);
                    assert_eq!(found, expected, "byte {byte} of {marks:?}");
                }
            }
        }
    }
}
