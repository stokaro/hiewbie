//! Find the bytes that were inserted or removed between two files.
//!
//! The right file is cut into blocks, and the left one is searched for each of
//! them at every offset. A block that the right file has twice says nothing and is
//! left out. A match grows to both sides as far as the bytes are equal. Of all
//! matches the longest chain that goes forward in both files stays, so a moved
//! block does not cross the others. The result is one anchor wherever the distance
//! between the files changes.
//!
//! The block size grows with the right file, so the index has a fixed limit, and
//! no step reads more than its budget.

use std::collections::HashMap;

use super::{Alignment, Anchor, MAX_ANCHORS};
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};

const MIN_BLOCK: u64 = 16;
const MAX_BLOCKS: u64 = 1 << 19;
/// Matches that the search keeps. More of them come from files with little in
/// common, and then the short ones go.
const MAX_MATCHES: usize = 1 << 16;
/// Bits that say whether a hash can be in the index.
const FILTER_BITS: u32 = 23;
const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;
/// The offset of a block that the right file has more than once.
const TWICE: u64 = u64::MAX;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Match {
    left: u64,
    right: u64,
    length: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    /// Hash the blocks of the right file from this offset.
    Index(u64),
    /// Search the left file from this offset.
    Scan(u64),
    /// Compare on behind a match.
    Grow(Match),
    Finished,
}

/// What the search found.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Aligned {
    /// Anchors that were added.
    pub anchors: usize,
    /// Places where both files have other bytes of another length, so that the
    /// bytes have no clear partner.
    pub unclear: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AlignProgress {
    /// Bytes of both files that are done, and all of them.
    Pending {
        done: u64,
        total: u64,
    },
    Finished(Aligned),
}

/// The search for anchors, in steps.
pub struct AnchorSearch {
    alignment: Alignment,
    block: usize,
    /// `MULTIPLIER` to the power of the block size less one.
    leading: u64,
    index: HashMap<u64, u64>,
    filter: Vec<u64>,
    matches: Vec<Match>,
    /// Matches shorter than this are not kept any more.
    shortest: u64,
    /// Bytes of the next read. It is small behind a match, because the next one
    /// is often near, and doubles up to the budget.
    chunk: usize,
    phase: Phase,
}

impl AnchorSearch {
    /// The anchors of `alignment` stay, and the new ones fit between them.
    #[must_use]
    pub fn new(alignment: &Alignment) -> Self {
        let block = alignment
            .right_len
            .div_ceil(MAX_BLOCKS)
            .next_power_of_two()
            .max(MIN_BLOCK) as usize;
        Self {
            alignment: alignment.clone(),
            block,
            leading: (1..block).fold(1, |power: u64, _| power.wrapping_mul(MULTIPLIER)),
            index: HashMap::new(),
            filter: vec![0; 1 << (FILTER_BITS - 6)],
            matches: Vec::new(),
            shortest: block as u64,
            chunk: 4 * block,
            phase: Phase::Index(0),
        }
    }

    /// The alignment with the anchors, after the search finished.
    #[must_use]
    pub fn into_alignment(self) -> Alignment {
        self.alignment
    }

    /// Work on at most about `budget` bytes.
    ///
    /// # Errors
    /// Returns an error when a file cannot be read or became shorter.
    pub fn step<L: ByteSource, R: ByteSource>(
        &mut self,
        left: &mut Document<L>,
        right: &mut Document<R>,
        budget: usize,
    ) -> Result<AlignProgress, Error> {
        let budget = budget.clamp(2 * self.block, MAX_READ_BYTES.max(2 * self.block));
        match self.phase {
            Phase::Index(at) => self.index_blocks(at, right, budget)?,
            Phase::Scan(at) => self.scan(at, left, right, budget)?,
            Phase::Grow(found) => self.grow(found, left, right, budget)?,
            Phase::Finished => {}
        }
        let (left_len, right_len) = (self.alignment.left_len, self.alignment.right_len);
        let done = match self.phase {
            Phase::Index(at) => at,
            Phase::Scan(at) => right_len.saturating_add(at),
            Phase::Grow(found) => right_len.saturating_add(found.left + found.length),
            Phase::Finished => return Ok(AlignProgress::Finished(self.finish()?)),
        };
        Ok(AlignProgress::Pending {
            done,
            total: right_len.saturating_add(left_len),
        })
    }

    fn index_blocks<R: ByteSource>(
        &mut self,
        at: u64,
        right: &mut Document<R>,
        budget: usize,
    ) -> Result<(), Error> {
        let whole = self.alignment.right_len / self.block as u64 * self.block as u64;
        let wanted = (whole - at).min((budget / self.block * self.block) as u64);
        let bytes = read(right, at, wanted as usize)?;
        for (number, block) in bytes.chunks_exact(self.block).enumerate() {
            // One byte again and again fits everywhere.
            if block.iter().all(|byte| *byte == block[0]) {
                continue;
            }
            let hash = hash(block);
            let offset = at + (number * self.block) as u64;
            self.filter[filter_word(hash)] |= filter_bit(hash);
            self.index
                .entry(hash)
                .and_modify(|known| *known = TWICE)
                .or_insert(offset);
        }
        self.phase = if at + wanted == whole {
            // Both files often begin with the same bytes.
            Phase::Grow(Match {
                left: 0,
                right: 0,
                length: 0,
            })
        } else {
            Phase::Index(at + wanted)
        };
        Ok(())
    }

    fn scan<L: ByteSource, R: ByteSource>(
        &mut self,
        at: u64,
        left: &mut Document<L>,
        right: &mut Document<R>,
        budget: usize,
    ) -> Result<(), Error> {
        let rest = self.alignment.left_len - at;
        if rest < self.block as u64 {
            self.phase = Phase::Finished;
            return Ok(());
        }
        let chunk = self.chunk.min(budget);
        self.chunk = 2 * chunk;
        let bytes = read(left, at, rest.min(chunk as u64) as usize)?;
        let mut rolling = hash(&bytes[..self.block]);
        let last = bytes.len() - self.block;
        for start in 0..=last {
            if self.filter[filter_word(rolling)] & filter_bit(rolling) != 0
                && let Some(&offset) = self.index.get(&rolling)
                && offset != TWICE
                && read(right, offset, self.block)? == bytes[start..start + self.block]
            {
                let found = Match {
                    left: at + start as u64,
                    right: offset,
                    length: self.block as u64,
                };
                self.phase = Phase::Grow(self.grow_back(found, left, right)?);
                return Ok(());
            }
            if start < last {
                rolling = rolling
                    .wrapping_sub(value(bytes[start]).wrapping_mul(self.leading))
                    .wrapping_mul(MULTIPLIER)
                    .wrapping_add(value(bytes[start + self.block]));
            }
        }
        self.phase = Phase::Scan(at + last as u64 + 1);
        Ok(())
    }

    /// Equal bytes in front of a match. They are mostly fewer than two blocks, or
    /// the match would have been found before.
    fn grow_back<L: ByteSource, R: ByteSource>(
        &self,
        mut found: Match,
        left: &mut Document<L>,
        right: &mut Document<R>,
    ) -> Result<Match, Error> {
        let floor = self
            .matches
            .last()
            .map_or(0, |last| last.left + last.length);
        let mut wanted = 2 * self.block as u64;
        // Behind a long repeated block the rest stays with the bytes before.
        while wanted <= MAX_READ_BYTES as u64 {
            let room = (found.left - floor).min(found.right).min(wanted);
            let before = read(left, found.left - room, room as usize)?;
            let other = read(right, found.right - room, room as usize)?;
            let pairs = before.iter().rev().zip(other.iter().rev());
            let equal = pairs.take_while(|(a, b)| a == b).count() as u64;
            found.left -= equal;
            found.right -= equal;
            found.length += equal;
            if equal < wanted {
                break;
            }
            wanted *= 2;
        }
        Ok(found)
    }

    fn grow<L: ByteSource, R: ByteSource>(
        &mut self,
        mut found: Match,
        left: &mut Document<L>,
        right: &mut Document<R>,
        budget: usize,
    ) -> Result<(), Error> {
        let (a, b) = (found.left + found.length, found.right + found.length);
        let rest = (self.alignment.left_len - a).min(self.alignment.right_len - b);
        let most = budget.min(MAX_READ_BYTES) as u64;
        let wanted = rest.min(found.length.clamp(self.block as u64, most)) as usize;
        let (first, second) = (read(left, a, wanted)?, read(right, b, wanted)?);
        let equal = first
            .iter()
            .zip(&second)
            .take_while(|(a, b)| a == b)
            .count();
        found.length += equal as u64;
        if equal == wanted && rest > wanted as u64 {
            self.phase = Phase::Grow(found);
            return Ok(());
        }
        self.phase = Phase::Scan(found.left + found.length);
        self.chunk = 4 * self.block;
        self.keep(found);
        Ok(())
    }

    fn keep(&mut self, mut found: Match) {
        // After removed bytes the match before can have grown over the first bytes
        // of this one by chance.
        if let Some(last) = self.matches.last() {
            let end = last.right + last.length;
            if (last.right..end).contains(&found.right) {
                let extra = (end - found.right).min(found.length);
                found.left += extra;
                found.right += extra;
                found.length -= extra;
            }
        }
        if found.length < self.shortest && found.left != 0 {
            return;
        }
        if found.length == 0 {
            return;
        }
        if self.matches.len() == MAX_MATCHES {
            while self.matches.len() > MAX_MATCHES / 2 {
                self.shortest *= 2;
                let shortest = self.shortest;
                self.matches.retain(|found| found.length >= shortest);
            }
            if found.length < self.shortest {
                return;
            }
        }
        self.matches.push(found);
    }

    /// Set the anchors, once.
    fn finish(&mut self) -> Result<Aligned, Error> {
        let given = self.alignment.anchors.clone();
        let mut matches = std::mem::take(&mut self.matches);
        matches.retain(|found| given.iter().all(|anchor| agrees(found, *anchor)));
        let mut matches = longest_chain(&matches);
        let free = MAX_ANCHORS.saturating_sub(given.len());
        if matches.len() > free {
            let mut lengths: Vec<u64> = matches.iter().map(|found| found.length).collect();
            lengths.sort_unstable_by(|a, b| b.cmp(a));
            let shortest = lengths.get(free).copied().unwrap_or(0);
            matches.retain(|found| found.length > shortest);
        }
        let mut result = Aligned::default();
        let mut given = given.into_iter().peekable();
        // The end of the bytes before, and the distance that holds there.
        let (mut left, mut right, mut distance) = (0, 0, 0);
        for found in matches {
            while let Some(anchor) = given.next_if(|anchor| anchor.left <= found.left) {
                distance = i128::from(anchor.right) - i128::from(anchor.left);
                (left, right) = (anchor.left, anchor.right);
            }
            let here = i128::from(found.right) - i128::from(found.left);
            if here != distance {
                let gaps = (
                    found.left.saturating_sub(left),
                    found.right.saturating_sub(right),
                );
                if gaps.0.min(gaps.1) >= self.block as u64 {
                    result.unclear += 1;
                }
                self.alignment.set(Anchor {
                    left: found.left,
                    right: found.right,
                })?;
                result.anchors += 1;
                distance = here;
            }
            (left, right) = (found.left + found.length, found.right + found.length);
        }
        for anchor in given {
            (left, right) = (anchor.left, anchor.right);
        }
        let rest = (
            self.alignment.left_len.saturating_sub(left),
            self.alignment.right_len.saturating_sub(right),
        );
        if rest.0 != rest.1 && rest.0.min(rest.1) >= self.block as u64 {
            result.unclear += 1;
        }
        Ok(result)
    }
}

/// Whether a match leaves an anchor of the user as it is.
fn agrees(found: &Match, anchor: Anchor) -> bool {
    let before =
        found.left + found.length <= anchor.left && found.right + found.length <= anchor.right;
    let after = found.left > anchor.left && found.right > anchor.right;
    let same = i128::from(found.right) - i128::from(found.left)
        == i128::from(anchor.right) - i128::from(anchor.left);
    before || after || same
}

/// The matches with the most bytes that go forward in both files. They are in the
/// order of the left file and do not overlap there.
fn longest_chain(matches: &[Match]) -> Vec<Match> {
    let mut ends: Vec<u64> = matches
        .iter()
        .map(|found| found.right + found.length)
        .collect();
    ends.sort_unstable();
    ends.dedup();
    // A Fenwick tree with the best chain that ends at each offset or before it.
    let mut best: Vec<(u64, usize)> = vec![(0, usize::MAX); ends.len() + 1];
    let mut before = vec![usize::MAX; matches.len()];
    let mut whole = (0, usize::MAX);
    for (number, found) in matches.iter().enumerate() {
        let mut chain = (0, usize::MAX);
        let mut at = ends.partition_point(|end| *end <= found.right);
        while at > 0 {
            if best[at].0 > chain.0 {
                chain = best[at];
            }
            at &= at - 1;
        }
        before[number] = chain.1;
        let total = (chain.0.saturating_add(found.length), number);
        if total.0 > whole.0 {
            whole = total;
        }
        let mut at = ends.partition_point(|end| *end < found.right + found.length) + 1;
        while at < best.len() {
            if total.0 > best[at].0 {
                best[at] = total;
            }
            at += at.isolate_lowest_one();
        }
    }
    let mut chain = Vec::new();
    let mut number = whole.1;
    while let Some(found) = matches.get(number) {
        chain.push(*found);
        number = before[number];
    }
    chain.reverse();
    chain
}

const fn value(byte: u8) -> u64 {
    byte as u64 + 1
}

fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |hash: u64, byte| {
        hash.wrapping_mul(MULTIPLIER).wrapping_add(value(*byte))
    })
}

const fn filter_word(hash: u64) -> usize {
    (mixed(hash) >> 6) as usize
}

const fn filter_bit(hash: u64) -> u64 {
    1 << (mixed(hash) & 63)
}

const fn mixed(hash: u64) -> u64 {
    hash.wrapping_mul(MULTIPLIER) >> (64 - FILTER_BITS)
}

fn read<S: ByteSource>(
    document: &mut Document<S>,
    offset: u64,
    length: usize,
) -> Result<Vec<u8>, Error> {
    let mut bytes = vec![0; length];
    let mut done = 0;
    while done < length {
        let end = length.min(done + MAX_READ_BYTES);
        let count =
            document.read_at(FileOffset::new(offset + done as u64), &mut bytes[done..end])?;
        if count == 0 {
            return Err(Error::Unavailable(
                "One of the files is shorter than before",
            ));
        }
        done += count;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
