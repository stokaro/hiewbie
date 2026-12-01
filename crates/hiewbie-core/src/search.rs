use std::ops::Range;
use std::sync::Arc;

use crate::document::DocumentRevision;
use crate::formats::{Endian, FileRange};
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};

mod hex;

pub use hex::HexSearchPattern;
use hex::MaskedMatcher;

/// Maximum search pattern size and prefix-table length.
pub const MAX_SEARCH_PATTERN_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SearchDirection {
    #[default]
    Forward,
    Backward,
}

impl SearchDirection {
    #[must_use]
    pub fn reversed(self) -> Self {
        match self {
            Self::Forward => Self::Backward,
            Self::Backward => Self::Forward,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SearchCase {
    #[default]
    Exact,
    AsciiInsensitive,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum SearchFold {
    Exact,
    Ascii,
    Map(Arc<[u8; 256]>),
    Utf16 {
        endian: Endian,
        odd: bool,
        case: SearchCase,
    },
}

impl SearchFold {
    fn accepts(&self, offset: u64, even: bool) -> bool {
        match self {
            Self::Utf16 { odd, .. } => (offset & 1 == 1) == *odd,
            _ => !even || offset & 1 == 0,
        }
    }

    fn apply(&self, bytes: &mut [u8], start: u64, outside: Option<u8>) {
        match self {
            Self::Exact => {}
            Self::Ascii => bytes.make_ascii_lowercase(),
            Self::Map(map) => {
                for byte in bytes {
                    *byte = map[usize::from(*byte)];
                }
            }
            Self::Utf16 {
                endian,
                odd,
                case: SearchCase::AsciiInsensitive,
            } => {
                let big = *endian == Endian::Big;
                let low_is_odd = *odd ^ big;
                let first = usize::from((start & 1 == 1) != low_is_odd);
                for index in (first..bytes.len()).step_by(2) {
                    let high = if big {
                        index.checked_sub(1)
                    } else {
                        Some(index + 1)
                    };
                    if high.and_then(|high| bytes.get(high)).copied().or(outside) == Some(0) {
                        bytes[index].make_ascii_lowercase();
                    }
                }
            }
            Self::Utf16 { .. } => {}
        }
    }

    fn pattern_start(&self) -> u64 {
        match self {
            Self::Utf16 { odd, .. } => u64::from(*odd),
            _ => 0,
        }
    }

    /// A chunk can end (LE) or start (BE) between the bytes of one word.
    /// Read its high byte only when the low byte can be folded.
    fn outside_high(&self, bytes: &[u8], start: u64, first: u64, end: u64) -> Option<u64> {
        let Self::Utf16 {
            endian,
            odd,
            case: SearchCase::AsciiInsensitive,
        } = self
        else {
            return None;
        };
        let stop = start + bytes.len() as u64;
        match endian {
            Endian::Big if start > first && (start & 1 == 1) != *odd => {
                bytes.first()?.is_ascii_uppercase().then_some(start - 1)
            }
            Endian::Little if stop < end && (stop & 1 == 1) != *odd => {
                bytes.last()?.is_ascii_uppercase().then_some(stop)
            }
            _ => None,
        }
    }
}

/// A validated byte query with optional length-preserving case folding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchRequest {
    pattern: SearchPattern,
    fold: SearchFold,
    non_overlapping_forward_repeat: bool,
    pub direction: SearchDirection,
    /// Half-open file byte range. A match must fit entirely inside it.
    pub scope: Option<Range<FileOffset>>,
    /// Require even absolute offsets for byte queries. UTF-16 has its own alignment.
    pub even: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum SearchPattern {
    Literal(Vec<u8>),
    Masked(HexSearchPattern),
    DifferentByte(u8),
}

impl SearchPattern {
    fn width(&self) -> usize {
        match self {
            Self::Literal(pattern) => pattern.len(),
            Self::Masked(pattern) => pattern.width(),
            Self::DifferentByte(_) => 1,
        }
    }
}

impl SearchRequest {
    pub fn bytes(bytes: Vec<u8>) -> Result<Self, Error> {
        Self::new(bytes, SearchFold::Exact)
    }

    pub fn utf8(text: String, case: SearchCase) -> Result<Self, Error> {
        let fold = match case {
            SearchCase::Exact => SearchFold::Exact,
            SearchCase::AsciiInsensitive => SearchFold::Ascii,
        };
        Self::new(text.into_bytes(), fold)
    }

    /// Search encoded UTF-16 at absolute offsets of the selected parity.
    /// Insensitive matching folds only ASCII code units and retains byte offsets.
    pub fn utf16(
        bytes: Vec<u8>,
        endian: Endian,
        odd: bool,
        case: SearchCase,
    ) -> Result<Self, Error> {
        if !bytes.len().is_multiple_of(2) {
            return Err(Error::InvalidPattern("UTF-16 requires complete code units"));
        }
        Self::new(bytes, SearchFold::Utf16 { endian, odd, case })
    }

    /// Compare already encoded bytes through the same map on both sides.
    pub fn mapped_bytes(bytes: Vec<u8>, map: Arc<[u8; 256]>) -> Result<Self, Error> {
        Self::new(bytes, SearchFold::Map(map))
    }

    /// Search exact bytes and whole-byte wildcards. An optional case map
    /// applies once to each exact pattern byte and to each source byte.
    pub fn byte_units(bytes: &[Option<u8>], map: Option<Arc<[u8; 256]>>) -> Result<Self, Error> {
        let pattern = HexSearchPattern::from_whole_bytes(bytes)?;
        Ok(Self::with_hex(
            &pattern,
            map.map_or(SearchFold::Exact, SearchFold::Map),
        ))
    }

    /// Search a parsed Hex query without case folding.
    pub fn hex(pattern: &HexSearchPattern) -> Self {
        Self::with_hex(pattern, SearchFold::Exact)
    }

    /// Resume a forward repeat after the entire match. Backward repeat still
    /// starts one byte before the previous match's first byte.
    #[must_use]
    pub fn with_non_overlapping_forward_repeat(mut self) -> Self {
        self.non_overlapping_forward_repeat = true;
        self
    }

    fn repeat_after(&self, hit: FileOffset) -> Option<FileOffset> {
        match self.direction {
            SearchDirection::Forward if self.non_overlapping_forward_repeat => {
                hit.get().checked_add(self.pattern.width() as u64)
            }
            SearchDirection::Forward => hit.get().checked_add(1),
            SearchDirection::Backward => hit.get().checked_sub(1),
        }
        .map(FileOffset::new)
    }

    fn with_hex(pattern: &HexSearchPattern, fold: SearchFold) -> Self {
        let pattern = pattern.exact_bytes().map_or_else(
            || SearchPattern::Masked(pattern.clone()),
            SearchPattern::Literal,
        );
        Self::with_pattern(pattern, fold)
    }

    pub(crate) fn different_byte(byte: u8) -> Self {
        Self::with_pattern(SearchPattern::DifferentByte(byte), SearchFold::Exact)
    }

    fn is_different_byte(&self) -> bool {
        matches!(self.pattern, SearchPattern::DifferentByte(_))
    }

    fn new(pattern: Vec<u8>, fold: SearchFold) -> Result<Self, Error> {
        if pattern.is_empty() {
            return Err(Error::InvalidPattern("the pattern is empty"));
        }
        if pattern.len() > MAX_SEARCH_PATTERN_BYTES {
            return Err(pattern_limit());
        }
        Ok(Self::with_pattern(SearchPattern::Literal(pattern), fold))
    }

    fn with_pattern(pattern: SearchPattern, fold: SearchFold) -> Self {
        Self {
            pattern,
            fold,
            non_overlapping_forward_repeat: false,
            direction: SearchDirection::Forward,
            scope: None,
            even: false,
        }
    }
}

fn pattern_limit() -> Error {
    Error::LimitExceeded {
        resource: "search pattern bytes",
        limit: MAX_SEARCH_PATTERN_BYTES,
    }
}

/// Result of one bounded search step. Drop a pending search to cancel it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchProgress {
    Pending {
        next: FileOffset,
    },
    Found(FileOffset),
    NotFound,
    /// A completed Other scan that leaves the cursor in place.
    DifferentByteMiss {
        boundary: Option<FileOffset>,
    },
}

/// Incremental search against one document generation.
///
/// Both matchers retain partial hits across chunks in either direction.
/// Literal queries use KMP. Masked queries bound both reads and state updates
/// per step.
#[derive(Debug)]
pub struct Search {
    matcher: SearchMatcher,
    width: u64,
    fold: SearchFold,
    direction: SearchDirection,
    scope: Option<Range<FileOffset>>,
    even: bool,
    start: FileOffset,
    next: Option<u64>,
    generation: u64,
    result: Option<SearchProgress>,
}

#[derive(Debug)]
enum SearchMatcher {
    Literal {
        pattern: Vec<u8>,
        prefixes: Vec<usize>,
        matched: usize,
    },
    Masked(MaskedMatcher),
    DifferentByte(u8),
}

impl SearchMatcher {
    fn literal(mut pattern: Vec<u8>, fold: &SearchFold, backward: bool) -> Self {
        fold.apply(&mut pattern, fold.pattern_start(), None);
        if backward {
            pattern.reverse();
        }
        let mut prefixes = vec![0; pattern.len()];
        let mut matched = 0;
        for index in 1..pattern.len() {
            matched = prefix_match(&pattern, &prefixes, matched, pattern[index]);
            prefixes[index] = matched;
        }
        Self::Literal {
            pattern,
            prefixes,
            matched: 0,
        }
    }

    fn advance(&mut self, byte: u8) -> bool {
        match self {
            Self::Literal {
                pattern,
                prefixes,
                matched,
            } => {
                *matched = prefix_match(pattern, prefixes, *matched, byte);
                if *matched == pattern.len() {
                    *matched = prefixes[*matched - 1];
                    return true;
                }
                false
            }
            Self::Masked(matcher) => matcher.advance(byte),
            Self::DifferentByte(origin) => byte != *origin,
        }
    }
}

impl Search {
    pub fn new(pattern: Vec<u8>, start: FileOffset, generation: u64) -> Result<Self, Error> {
        Ok(Self::from_request(
            &SearchRequest::bytes(pattern)?,
            start,
            generation,
        ))
    }

    /// Search from an inclusive candidate start offset in the requested direction.
    #[must_use]
    pub fn from_request(request: &SearchRequest, start: FileOffset, generation: u64) -> Self {
        let backward = request.direction == SearchDirection::Backward;
        let matcher = match &request.pattern {
            SearchPattern::Literal(pattern) => {
                SearchMatcher::literal(pattern.clone(), &request.fold, backward)
            }
            SearchPattern::Masked(pattern) => {
                SearchMatcher::Masked(MaskedMatcher::new(pattern, backward, |mut byte| {
                    request.fold.apply(std::slice::from_mut(&mut byte), 0, None);
                    byte
                }))
            }
            SearchPattern::DifferentByte(byte) => SearchMatcher::DifferentByte(*byte),
        };
        Self {
            matcher,
            width: request.pattern.width() as u64,
            fold: request.fold.clone(),
            direction: request.direction,
            scope: request.scope.clone(),
            even: request.even,
            start,
            next: None,
            generation,
            result: None,
        }
    }

    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<SearchProgress, Error> {
        if document.generation() == u64::MAX {
            return Err(Error::GenerationExhausted);
        }
        if document.generation() != self.generation {
            return Err(Error::StaleSearch {
                expected: self.generation,
                actual: document.generation(),
            });
        }
        if let Some(result) = self.result {
            return Ok(result);
        }

        let (first, end) = self.scope.as_ref().map_or((0, document.len()), |scope| {
            (scope.start.get(), scope.end.get())
        });
        if first > end {
            return Err(Error::InvalidPattern("search scope is reversed"));
        }
        for offset in [end, self.start.get()] {
            if offset > document.len() {
                return Err(Error::OutOfBounds {
                    offset,
                    length: 0,
                    document_len: document.len(),
                });
            }
        }

        let width = self.width;
        let forward = self.direction == SearchDirection::Forward;
        // Backward scanning consumes bytes in reverse order, starting after
        // the rightmost candidate's final byte. A hit's offset is still its
        // first byte, regardless of traversal direction.
        let mut next = self.next.unwrap_or(if forward {
            self.start.get().clamp(first, end)
        } else if self.start.get() < first {
            first
        } else {
            self.start.get().saturating_add(width).min(end)
        });
        let boundary = if forward { end } else { first };
        let remaining = next.abs_diff(boundary);
        let (needed, read_limit) = match &self.matcher {
            SearchMatcher::Literal { matched, .. } => (width - *matched as u64, MAX_READ_BYTES),
            SearchMatcher::DifferentByte(_) => (1, MAX_READ_BYTES),
            SearchMatcher::Masked(matcher) => (
                if self.next.is_none() { width } else { 1 },
                matcher.byte_budget(),
            ),
        };
        if remaining < needed {
            return Ok(self.finish(SearchProgress::NotFound));
        }

        let count = remaining.min(budget.min(read_limit) as u64) as usize;
        if count == 0 {
            return Ok(SearchProgress::Pending {
                next: FileOffset::new(next),
            });
        }
        let mut buffer = vec![0; count];
        let read_start = if forward { next } else { next - count as u64 };
        // Read before advancing any search state, so an I/O failure is retryable.
        document.read_at(FileOffset::new(read_start), &mut buffer)?;
        let outside = if let Some(offset) = self.fold.outside_high(&buffer, read_start, first, end)
        {
            let mut high = [0];
            document.read_at(FileOffset::new(offset), &mut high)?;
            Some(high[0])
        } else {
            None
        };
        self.fold.apply(&mut buffer, read_start, outside);
        if !forward {
            buffer.reverse();
        }
        for byte in buffer {
            next = if forward { next + 1 } else { next - 1 };
            if self.matcher.advance(byte) {
                let hit = if forward { next - width } else { next };
                if self.fold.accepts(hit, self.even) {
                    return Ok(self.finish(SearchProgress::Found(FileOffset::new(hit))));
                }
            }
        }

        self.next = Some(next);
        if next == boundary {
            Ok(self.finish(SearchProgress::NotFound))
        } else {
            Ok(SearchProgress::Pending {
                next: FileOffset::new(next),
            })
        }
    }

    fn finish(&mut self, result: SearchProgress) -> SearchProgress {
        self.result = Some(result);
        result
    }
}

fn prefix_match(pattern: &[u8], prefixes: &[usize], mut matched: usize, byte: u8) -> usize {
    while matched != 0 && byte != pattern[matched] {
        matched = prefixes[matched - 1];
    }
    matched + usize::from(byte == pattern[matched])
}

/// Completed query and pending scan owned by the document editor. A canceled
/// or failed scan leaves the previously completed query and its resume point.
#[derive(Debug, Default)]
pub(crate) struct SearchSession {
    completed: Option<CompletedSearch>,
    pending: Option<(SearchRequest, Search, bool)>,
    ready: Option<(SearchRequest, SearchProgress, DocumentRevision, bool)>,
    last_hit: Option<(FileRange, u64)>,
    hide_match_highlight: bool,
    direction: SearchDirection,
}

#[derive(Debug)]
struct CompletedSearch {
    request: SearchRequest,
    resume: SearchResume,
    generation: u64,
}

#[derive(Clone, Copy, Debug)]
enum SearchResume {
    At(FileOffset),
    Boundary,
    After(FileOffset),
    Exhausted(Option<FileOffset>),
}

impl SearchSession {
    pub(crate) fn last_hit(&self, generation: u64) -> Option<FileRange> {
        self.last_hit
            .filter(|(_, hit_generation)| *hit_generation == generation)
            .map(|(range, _)| range)
    }

    pub(crate) fn highlighted_hit(&self, generation: u64) -> Option<FileRange> {
        if self.hide_match_highlight {
            None
        } else {
            self.last_hit(generation)
        }
    }

    pub(crate) fn show_match_highlight(&mut self) {
        self.hide_match_highlight = false;
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.pending.is_some() || self.ready.is_some()
    }

    pub(crate) fn is_different_byte_pending(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|(request, ..)| request.is_different_byte())
            || self
                .ready
                .as_ref()
                .is_some_and(|(request, ..)| request.is_different_byte())
    }

    pub(crate) fn direction(&self) -> SearchDirection {
        self.direction
    }

    pub(crate) fn uses_block(&self) -> bool {
        self.pending
            .as_ref()
            .map(|(request, ..)| request)
            .or_else(|| self.ready.as_ref().map(|(request, ..)| request))
            .filter(|request| !request.is_different_byte())
            .or_else(|| self.completed.as_ref().map(|search| &search.request))
            .is_some_and(|request| request.scope.is_some())
    }

    pub(crate) fn miss_boundary(&self, generation: u64, len: u64) -> Option<FileOffset> {
        let search = self.completed.as_ref()?;
        if search.generation != generation || !matches!(search.resume, SearchResume::Exhausted(_)) {
            return None;
        }
        let (first, end) = search.request.scope.as_ref().map_or((0, len), |range| {
            (range.start.get(), range.end.get().min(len))
        });
        (first < end).then(|| {
            FileOffset::new(match search.request.direction {
                SearchDirection::Forward => end - 1,
                SearchDirection::Backward => first,
            })
        })
    }

    pub(crate) fn reverse(&mut self, cursor: FileOffset, generation: u64) -> SearchDirection {
        self.direction = self.direction.reversed();
        if let Some(completed) = &mut self.completed {
            completed.request.direction = self.direction;
            completed.resume = if completed.generation == generation {
                match completed.resume {
                    SearchResume::Exhausted(Some(hit)) => SearchResume::After(hit),
                    SearchResume::Exhausted(None) => SearchResume::At(cursor),
                    resume => resume,
                }
            } else {
                SearchResume::At(cursor)
            };
            completed.generation = generation;
        }
        self.direction
    }

    pub(crate) fn cancel(&mut self) {
        self.pending = None;
        self.ready = None;
    }

    pub(crate) fn reset(&mut self, cursor: FileOffset, generation: u64) {
        if let Some(completed) = &mut self.completed {
            completed.resume = SearchResume::At(cursor);
            completed.generation = generation;
        }
    }

    pub(crate) fn restart_at_boundary(&mut self, generation: u64) {
        if let Some(completed) = &mut self.completed {
            completed.resume = SearchResume::Boundary;
            completed.generation = generation;
        }
    }

    pub(crate) fn start(&mut self, request: SearchRequest, cursor: FileOffset, generation: u64) {
        self.begin(request, cursor, generation, false);
    }

    fn begin(&mut self, request: SearchRequest, cursor: FileOffset, generation: u64, repeat: bool) {
        let search = Search::from_request(&request, cursor, generation);
        self.pending = Some((request, search, repeat));
        self.ready = None;
    }

    pub(crate) fn repeat(&mut self, cursor: FileOffset, generation: u64, len: u64) -> SearchRepeat {
        let Some(completed) = &self.completed else {
            return SearchRepeat::NoQuery;
        };
        let next_start = if completed.generation == generation {
            match completed.resume {
                SearchResume::At(start) => Some(start),
                SearchResume::Boundary => {
                    Some(FileOffset::new(match completed.request.direction {
                        SearchDirection::Forward => 0,
                        SearchDirection::Backward => len.saturating_sub(1),
                    }))
                }
                SearchResume::After(hit) => completed.request.repeat_after(hit),
                SearchResume::Exhausted(_) => None,
            }
        } else {
            Some(cursor)
        };
        let Some(start) = next_start.filter(|offset| offset.get() < len) else {
            return SearchRepeat::Exhausted;
        };
        self.begin(completed.request.clone(), start, generation, true);
        SearchRepeat::Started
    }

    pub(crate) fn scan<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<Option<SearchProgress>, Error> {
        if let Some((_, progress, ..)) = &self.ready {
            return Ok(Some(*progress));
        }
        let Some((request, mut search, repeat)) = self.pending.take() else {
            return Ok(None);
        };
        let progress = search.step(document, budget)?;
        match progress {
            SearchProgress::Pending { .. } => self.pending = Some((request, search, repeat)),
            SearchProgress::Found(_)
            | SearchProgress::NotFound
            | SearchProgress::DifferentByteMiss { .. } => {
                self.ready = Some((request, progress, document.revision()?, repeat));
            }
        }
        Ok(Some(progress))
    }

    pub(crate) fn accept<S: ByteSource>(
        &mut self,
        document: &Document<S>,
    ) -> Result<Option<SearchProgress>, Error> {
        let Some((request, progress, revision, repeat)) = self.ready.take() else {
            return Ok(None);
        };
        let generation = document.generation();
        if revision.generation() != generation {
            return Err(Error::StaleSearch {
                expected: revision.generation(),
                actual: generation,
            });
        }
        if !revision.matches(document) {
            return Err(Error::Analysis(
                "document was replaced during search".into(),
            ));
        }
        if let SearchPattern::DifferentByte(byte) = &request.pattern {
            if progress == SearchProgress::NotFound {
                if request.direction == SearchDirection::Backward {
                    return Ok(Some(SearchProgress::DifferentByteMiss { boundary: None }));
                }
                if *byte == 0 {
                    return Ok(Some(SearchProgress::DifferentByteMiss {
                        boundary: Some(FileOffset::new(document.len())),
                    }));
                }
            }
            self.hide_match_highlight = true;
            return Ok(Some(progress));
        }
        if let SearchProgress::Found(hit) = progress {
            self.last_hit = Some((
                FileRange {
                    offset: hit,
                    len: request.pattern.width() as u64,
                },
                generation,
            ));
            self.show_match_highlight();
        }
        let resume = if let SearchProgress::Found(hit) = progress {
            SearchResume::After(hit)
        } else {
            let previous_hit = self.completed.as_ref().and_then(|previous| {
                if repeat
                    && previous.generation == generation
                    && let SearchResume::After(hit) = previous.resume
                {
                    Some(hit)
                } else {
                    None
                }
            });
            SearchResume::Exhausted(previous_hit)
        };
        self.direction = request.direction;
        self.completed = Some(CompletedSearch {
            request,
            resume,
            generation,
        });
        Ok(Some(progress))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SearchRepeat {
    Started,
    NoQuery,
    Exhausted,
}
