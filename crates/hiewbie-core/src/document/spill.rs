//! Pending overwrites kept on disk past the memory bound (ADR 0017).
//!
//! The platform adapter supplies an append-only [`SpillStore`]. The document
//! writes immutable segments to it and keeps a bounded index in memory. Each
//! segment holds ordered runs of replacement bytes at logical offsets, and
//! no two segments overlap. Every segment is written twice in a row. Every
//! read checks a copy's SHA-256 and its structure before any byte is used,
//! and reads the second copy when the first one fails.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    ops::Range,
    sync::{Arc, Mutex, PoisonError},
};

use sha2::{Digest, Sha256};

use crate::{Error, MAX_EDIT_BYTES, MAX_PENDING_BYTES};

mod checkpoint;
mod mapping;
mod salvage;
pub(super) use mapping::Mapping;

/// Default bound on the bytes one document writes to its store, including
/// both copies of each segment and segments that a later move to disk
/// replaced.
pub const MAX_SPILL_BYTES: usize = 1 << 30;
/// Default bound on the segments of one document's store.
pub const MAX_SPILL_SEGMENTS: usize = 65_536;
/// Encoded bytes at which a segment is closed.
const SEGMENT_BYTES: usize = 64 * 1024;
/// Prefix shared by all segments. Adapters use it to identify orphaned stores.
pub const SPILL_SIGNATURE: [u8; 8] = *b"HBSPILL1";
/// Magic, first offset, end offset, byte count and run count.
const HEADER_BYTES: usize = 8 + 8 + 8 + 4 + 4;
/// Logical offset and length of one run.
const RUN_HEADER_BYTES: usize = 8 + 4;

/// Private append-only storage for one document's spilled pending edits.
///
/// The adapter owns the backing resource. The document only appends, reads
/// back what it appended, and truncates. It never asks for a path.
pub trait SpillStore: std::fmt::Debug + Send + Sync {
    /// Bytes stored so far.
    fn len(&self) -> u64;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Append at the end. On failure part of `bytes` may remain; the document
    /// truncates back to the previous length.
    fn append(&mut self, bytes: &[u8]) -> io::Result<()>;

    /// Fill `out` completely from `offset`, or fail.
    fn read_exact_at(&self, offset: u64, out: &mut [u8]) -> io::Result<()>;

    /// Drop every byte at and after `len`. Zero may release the resource.
    fn truncate(&mut self, len: u64) -> io::Result<()>;
}

/// The bounds of one document's spill.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpillLimits {
    /// Pending values and restored markers kept in memory. The document
    /// keeps this between one overwrite span and [`MAX_PENDING_BYTES`].
    pub memory_entries: usize,
    /// Bytes written to the store.
    pub bytes: usize,
    /// Segments in the store.
    pub segments: usize,
}

impl Default for SpillLimits {
    fn default() -> Self {
        Self {
            memory_entries: MAX_PENDING_BYTES,
            bytes: MAX_SPILL_BYTES,
            segments: MAX_SPILL_SEGMENTS,
        }
    }
}

impl SpillLimits {
    /// Resource reported in [`Error::LimitExceeded`] for the byte budget.
    pub const BYTE_RESOURCE: &'static str = "spilled pending edit bytes";
    /// Resource reported in [`Error::LimitExceeded`] for the index budget.
    pub const SEGMENT_RESOURCE: &'static str = "spilled pending edit segments";

    pub(super) fn memory(self) -> usize {
        self.memory_entries.clamp(MAX_EDIT_BYTES, MAX_PENDING_BYTES)
    }
}

/// One immutable segment in the store.
#[derive(Clone, Debug)]
pub(super) struct Segment {
    /// The lowest logical offset with a byte in this segment.
    first: u64,
    /// One past the highest such offset.
    end: u64,
    /// Offset in the immutable record corresponding to `first`. A splice
    /// can clip or relocate this view without rewriting either copy.
    source: u64,
    /// The first copy; the second one follows at `at + len`.
    at: u64,
    len: u32,
    digest: [u8; 32],
}

/// A checked segment: runs of `(offset, start in data, length)`.
#[derive(Debug)]
struct Decoded {
    at: u64,
    runs: Vec<(u64, u32, u32)>,
    data: Vec<u8>,
}

impl Decoded {
    /// Visit the bytes in `range` in ascending order.
    fn for_each(&self, range: &Range<u64>, f: &mut impl FnMut(u64, u8)) {
        let first = self
            .runs
            .partition_point(|&(offset, _, len)| offset + u64::from(len) <= range.start);
        for &(offset, start, len) in &self.runs[first..] {
            if offset >= range.end {
                break;
            }
            let from = range.start.max(offset);
            let to = range.end.min(offset + u64::from(len));
            let data = start as usize + (from - offset) as usize;
            for (index, &byte) in self.data[data..data + (to - from) as usize]
                .iter()
                .enumerate()
            {
                f(from + index as u64, byte);
            }
        }
    }
}

/// The disk tier of one document's pending overwrites.
#[derive(Debug)]
pub(super) struct Spill {
    store: Box<dyn SpillStore>,
    limits: SpillLimits,
    segments: Box<[Segment]>,
    cache: Mutex<Option<Arc<Decoded>>>,
}

fn integrity() -> Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "spilled pending edits failed their integrity check",
    )
    .into()
}

impl Spill {
    pub(super) fn new(store: Box<dyn SpillStore>, limits: SpillLimits) -> Self {
        Self {
            store,
            limits,
            segments: Box::default(),
            cache: Mutex::new(None),
        }
    }

    pub(super) const fn limits(&self) -> SpillLimits {
        self.limits
    }

    pub(super) fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub(super) fn segment_count(&self) -> usize {
        self.segments.len()
    }

    pub(super) fn stored_bytes(&self) -> u64 {
        self.store.len()
    }

    /// Whether a segment's range includes `offset`, without reading it.
    pub(super) fn covers(&self, offset: u64) -> bool {
        self.segment_at(offset).is_some()
    }

    fn segment_at(&self, offset: u64) -> Option<&Segment> {
        let index = self
            .segments
            .partition_point(|segment| segment.end <= offset);
        self.segments
            .get(index)
            .filter(|segment| segment.first <= offset)
    }

    /// The spilled byte at `offset`.
    pub(super) fn get(&self, offset: u64) -> Result<Option<u8>, Error> {
        let Some(segment) = self.segment_at(offset) else {
            return Ok(None);
        };
        let decoded = self.decode(segment)?;
        let mut found = None;
        segment.visit(
            &decoded,
            offset..offset.saturating_add(1),
            &mut |_, byte| {
                found = Some(byte);
            },
        );
        Ok(found)
    }

    /// Visit the spilled bytes in `range` in ascending order.
    pub(super) fn for_each(&self, range: Range<u64>, f: impl FnMut(u64, u8)) -> Result<(), Error> {
        self.visit(&self.segments, range, f)
    }

    pub(super) fn visit(
        &self,
        segments: &[Segment],
        range: Range<u64>,
        f: impl FnMut(u64, u8),
    ) -> Result<(), Error> {
        self.visit_visible(segments, range, &[], |_| false, f)
    }

    pub(super) fn visit_visible(
        &self,
        segments: &[Segment],
        range: Range<u64>,
        omitted: &[u64],
        hidden: impl Fn(Range<u64>) -> bool,
        mut f: impl FnMut(u64, u8),
    ) -> Result<(), Error> {
        let first = segments.partition_point(|segment| segment.end <= range.start);
        for segment in &segments[first..] {
            if segment.first >= range.end {
                break;
            }
            if omitted.binary_search(&segment.first).is_ok() {
                continue;
            }
            match self.decode(segment) {
                Ok(decoded) => segment.visit(&decoded, range.clone(), &mut f),
                Err(_) if hidden(segment.first.max(range.start)..segment.end.min(range.end)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Release every segment and the store's bytes. A store that cannot
    /// truncate keeps unreachable bytes until it is dropped.
    pub(super) fn clear(&mut self) {
        self.segments = Box::default();
        self.clear_cache();
        let _ = self.store.truncate(0);
    }

    pub(super) fn clear_cache(&self) {
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Validate both sides of a history step using the store as it is now.
    /// A successful read cached before a failure must not mask a lost segment.
    pub(super) fn verify_exchange(&self, other: &[Segment]) -> Result<(), Error> {
        self.clear_cache();
        for segment in self.segments.iter().chain(other) {
            self.decode(segment)?;
        }
        Ok(())
    }

    pub(super) fn exchange(&mut self, other: &mut Box<[Segment]>) {
        std::mem::swap(&mut self.segments, other);
        self.clear_cache();
    }

    fn decode(&self, segment: &Segment) -> Result<Arc<Decoded>, Error> {
        {
            let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(decoded) = cache.as_ref().filter(|decoded| decoded.at == segment.at) {
                return Ok(Arc::clone(decoded));
            }
        }
        let (_, decoded) = self.read_record(segment)?;
        let decoded = Arc::new(decoded);
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&decoded));
        Ok(decoded)
    }

    fn read_record(&self, segment: &Segment) -> Result<(Vec<u8>, Decoded), Error> {
        let mut encoded = vec![0; segment.len as usize];
        let mut failure = None;
        // The first copy that reads, matches its digest and parses wins. When
        // neither does, a transient read failure takes precedence over
        // damage. A retry may recover that copy without dropping any bytes.
        for copy in [segment.at, segment.at + u64::from(segment.len)] {
            if let Err(error) = self.store.read_exact_at(copy, &mut encoded) {
                let error = Error::from(error);
                if failure.is_none() || !salvage::is_damage(&error) {
                    failure = Some(error);
                }
                continue;
            }
            let decoded = (<[u8; 32]>::from(Sha256::digest(&encoded)) == segment.digest)
                .then(|| parse(&encoded, segment))
                .flatten();
            let Some(decoded) = decoded else {
                failure.get_or_insert_with(integrity);
                continue;
            };
            return Ok((encoded, decoded));
        }
        Err(failure.unwrap_or_else(integrity))
    }

    /// The first copy of each segment and its length.
    #[cfg(test)]
    pub(super) fn copies(&self) -> Vec<(u64, u32)> {
        self.segments
            .iter()
            .map(|segment| (segment.at, segment.len))
            .collect()
    }

    /// Merge the memory tier into the disk tier. Segments that the memory
    /// tier touches are rewritten, the others stay. On failure the store is
    /// truncated back and the index is unchanged.
    pub(super) fn absorb(
        &mut self,
        memory: &BTreeMap<u64, u8>,
        restored: &BTreeSet<u64>,
    ) -> Result<Box<[Segment]>, Error> {
        let start = self.store.len();
        let result = self.merge(memory, restored);
        match result {
            Ok(segments) => Ok(std::mem::replace(
                &mut self.segments,
                segments.into_boxed_slice(),
            )),
            Err(error) => {
                // If the truncation fails too, the index still never refers
                // past `start`: the tail is unreachable, and the limits
                // still count it.
                let _ = self.store.truncate(start);
                Err(error)
            }
        }
    }

    fn merge(
        &mut self,
        memory: &BTreeMap<u64, u8>,
        restored: &BTreeSet<u64>,
    ) -> Result<Vec<Segment>, Error> {
        let mut updates = Updates::new(memory, restored);
        let mut writer = Writer::default();
        let mut next = Vec::new();
        let old = std::mem::take(&mut self.segments);
        let result = (|| {
            for segment in &old {
                while let Some((offset, value)) = updates.peek()
                    && offset < segment.first
                {
                    if let Some(byte) = value {
                        writer.push(offset, byte, self, &mut next)?;
                    }
                    updates.next();
                }
                if updates
                    .peek()
                    .is_none_or(|(offset, _)| offset >= segment.end)
                {
                    writer.close(self, &mut next)?;
                    self.check_segments(next.len() + 1)?;
                    next.push(segment.clone());
                    continue;
                }
                let decoded = self.decode(segment)?;
                let mut failure = None;
                segment.visit(&decoded, segment.first..segment.end, &mut |offset, byte| {
                    if failure.is_some() {
                        return;
                    }
                    let mut emit = |offset, byte| {
                        if failure.is_none()
                            && let Err(error) = writer.push(offset, byte, self, &mut next)
                        {
                            failure = Some(error);
                        }
                    };
                    while let Some((update, value)) = updates.peek()
                        && update < offset
                    {
                        if let Some(value) = value {
                            emit(update, value);
                        }
                        updates.next();
                    }
                    match updates.peek() {
                        Some((update, value)) if update == offset => {
                            if let Some(value) = value {
                                emit(offset, value);
                            }
                            updates.next();
                        }
                        _ => emit(offset, byte),
                    }
                });
                if let Some(error) = failure {
                    return Err(error);
                }
                while let Some((offset, value)) = updates.peek()
                    && offset < segment.end
                {
                    if let Some(byte) = value {
                        writer.push(offset, byte, self, &mut next)?;
                    }
                    updates.next();
                }
            }
            for (offset, value) in updates.by_ref() {
                if let Some(byte) = value {
                    writer.push(offset, byte, self, &mut next)?;
                }
            }
            writer.close(self, &mut next)?;
            Ok(next)
        })();
        self.segments = old;
        result
    }

    fn check_segments(&self, count: usize) -> Result<(), Error> {
        if count > self.limits.segments {
            return Err(Error::LimitExceeded {
                resource: SpillLimits::SEGMENT_RESOURCE,
                limit: self.limits.segments,
            });
        }
        Ok(())
    }

    fn append(
        &mut self,
        encoded: &[u8],
        next: &mut Vec<Segment>,
        first: u64,
        end: u64,
    ) -> Result<(), Error> {
        self.check_segments(next.len() + 1)?;
        let at = self.store.len();
        if (encoded.len() as u64)
            .checked_mul(2)
            .and_then(|copies| at.checked_add(copies))
            .is_none_or(|end| end > self.limits.bytes as u64)
        {
            return Err(Error::LimitExceeded {
                resource: SpillLimits::BYTE_RESOURCE,
                limit: self.limits.bytes,
            });
        }
        // A second copy lets a read survive damage to one of them.
        self.store.append(encoded)?;
        self.store.append(encoded)?;
        next.push(Segment {
            first,
            end,
            source: first,
            at,
            len: u32::try_from(encoded.len()).map_err(|_| integrity())?,
            digest: Sha256::digest(encoded).into(),
        });
        Ok(())
    }
}

/// The memory tier in ascending order: a value, or `None` for a byte
/// restored to its baseline.
pub(super) struct Updates<'a> {
    memory: std::iter::Peekable<std::collections::btree_map::Iter<'a, u64, u8>>,
    restored: std::iter::Peekable<std::collections::btree_set::Iter<'a, u64>>,
}

impl<'a> Updates<'a> {
    pub(super) fn new(memory: &'a BTreeMap<u64, u8>, restored: &'a BTreeSet<u64>) -> Self {
        Self {
            memory: memory.iter().peekable(),
            restored: restored.iter().peekable(),
        }
    }

    fn peek(&mut self) -> Option<(u64, Option<u8>)> {
        match (self.memory.peek(), self.restored.peek()) {
            (Some(&(&offset, &byte)), Some(&&restored)) if offset < restored => {
                Some((offset, Some(byte)))
            }
            (_, Some(&&restored)) => Some((restored, None)),
            (Some(&(&offset, &byte)), None) => Some((offset, Some(byte))),
            (None, None) => None,
        }
    }
}

impl Iterator for Updates<'_> {
    type Item = (u64, Option<u8>);

    fn next(&mut self) -> Option<Self::Item> {
        let item = self.peek()?;
        if item.1.is_some() {
            self.memory.next();
        } else {
            self.restored.next();
        }
        Some(item)
    }
}

/// Builds segments from ascending bytes.
#[derive(Default)]
struct Writer {
    encoded: Vec<u8>,
    first: u64,
    /// One past the last byte pushed.
    end: u64,
    count: u32,
    runs: u32,
    /// Where the open run's length is stored in `encoded`.
    run_length_at: usize,
    run_len: u32,
}

impl Writer {
    fn push(
        &mut self,
        offset: u64,
        byte: u8,
        spill: &mut Spill,
        next: &mut Vec<Segment>,
    ) -> Result<(), Error> {
        let extends = !self.encoded.is_empty() && offset == self.end;
        let needed = if extends { 1 } else { RUN_HEADER_BYTES + 1 };
        if !self.encoded.is_empty() && self.encoded.len() + needed > SEGMENT_BYTES {
            self.close(spill, next)?;
            return self.push(offset, byte, spill, next);
        }
        if self.encoded.is_empty() {
            self.encoded.resize(HEADER_BYTES, 0);
            self.first = offset;
        }
        if extends {
            self.run_len += 1;
            let at = self.run_length_at;
            self.encoded[at..at + 4].copy_from_slice(&self.run_len.to_le_bytes());
        } else {
            self.encoded.extend_from_slice(&offset.to_le_bytes());
            self.run_length_at = self.encoded.len();
            self.run_len = 1;
            self.encoded.extend_from_slice(&1_u32.to_le_bytes());
            self.runs += 1;
        }
        self.encoded.push(byte);
        self.end = offset + 1;
        self.count += 1;
        Ok(())
    }

    fn close(&mut self, spill: &mut Spill, next: &mut Vec<Segment>) -> Result<(), Error> {
        if self.encoded.is_empty() {
            return Ok(());
        }
        self.encoded[..8].copy_from_slice(&SPILL_SIGNATURE);
        self.encoded[8..16].copy_from_slice(&self.first.to_le_bytes());
        self.encoded[16..24].copy_from_slice(&self.end.to_le_bytes());
        self.encoded[24..28].copy_from_slice(&self.count.to_le_bytes());
        self.encoded[28..32].copy_from_slice(&self.runs.to_le_bytes());
        let encoded = std::mem::take(&mut self.encoded);
        let (first, end) = (self.first, self.end);
        *self = Self::default();
        spill.append(&encoded, next, first, end)
    }
}

/// Check and decode one segment's bytes against its index entry.
fn parse(encoded: &[u8], segment: &Segment) -> Option<Decoded> {
    let field = |at: usize, width: usize| encoded.get(at..at + width);
    let u64_at = |at| {
        field(at, 8)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u64::from_le_bytes)
    };
    let u32_at = |at| {
        field(at, 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
    };
    let first = u64_at(8)?;
    let end = u64_at(16)?;
    if field(0, 8)? != SPILL_SIGNATURE
        || first >= end
        || segment.first >= segment.end
        || segment.source < first
        || segment.source.checked_add(segment.end - segment.first)? > end
    {
        return None;
    }
    let count = u32_at(24)?;
    let run_count = u32_at(28)?;
    let mut runs = Vec::with_capacity((run_count as usize).min(encoded.len() / RUN_HEADER_BYTES));
    let mut data = Vec::with_capacity((count as usize).min(encoded.len()));
    let mut at = HEADER_BYTES;
    let mut previous_end = first;
    for index in 0..run_count {
        let offset = u64_at(at)?;
        let len = u32_at(at + 8)?;
        let run_end = offset.checked_add(u64::from(len))?;
        if len == 0
            || offset < previous_end
            || (index > 0 && offset == previous_end)
            || run_end > end
        {
            return None;
        }
        if index == 0 && offset != first {
            return None;
        }
        let bytes = field(at + RUN_HEADER_BYTES, len as usize)?;
        runs.push((offset, u32::try_from(data.len()).ok()?, len));
        data.extend_from_slice(bytes);
        at += RUN_HEADER_BYTES + len as usize;
        previous_end = run_end;
    }
    if at != encoded.len() || previous_end != end || data.len() != count as usize {
        return None;
    }
    Some(Decoded {
        at: segment.at,
        runs,
        data,
    })
}
