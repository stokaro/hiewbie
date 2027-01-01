//! Exact decoded-text search with physical source spans for ISO-2022-JP.

use std::{collections::VecDeque, ops::Range, sync::Arc};

use crate::encoding::{
    DecodeStatus, DecodedUnit, Decoder, DecoderIndexPosition, DecoderSeek, EncodingId,
    MAX_DECODE_UNITS,
};
use crate::formats::FileRange;
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};

use super::{
    MAX_SEARCH_PATTERN_BYTES, SearchCase, SearchDirection, SearchFold, SearchPattern,
    SearchProgress, SearchRequest, pattern_limit, prefix_match, prefix_table,
};

#[derive(Clone, Debug)]
pub(super) struct Pattern {
    id: EncodingId,
    chars: Arc<[char]>,
    prefixes: Arc<[usize]>,
}

impl SearchRequest {
    pub(super) fn stateful(text: &str, id: EncodingId, case: SearchCase) -> Result<Self, Error> {
        if case != SearchCase::Exact {
            return Err(Error::Unavailable(
                "ISO-2022-JP text search requires exact case",
            ));
        }
        if text.is_empty() {
            return Err(Error::InvalidPattern("the pattern is empty"));
        }
        if text.len() > MAX_SEARCH_PATTERN_BYTES {
            return Err(pattern_limit());
        }
        let chars: Arc<[char]> = text.chars().collect();
        let prefixes = prefix_table(&chars).into();
        Ok(Self::with_pattern(
            SearchPattern::Stateful(Pattern {
                id,
                chars,
                prefixes,
            }),
            SearchFold::Exact,
        ))
    }
}

#[derive(Debug)]
pub(super) struct Matcher {
    pattern: Pattern,
    direction: SearchDirection,
    origin: u64,
    even: bool,
    window: Option<Window>,
    hit: Option<FileRange>,
}

#[derive(Debug)]
struct Window {
    starts: Range<u64>,
    read_end: u64,
    seek: DecoderSeek,
    decoder: Option<Decoder>,
    matches: Matches,
}

#[derive(Debug, Default)]
struct Matches {
    positions: VecDeque<u64>,
    matched: usize,
    hit: Option<FileRange>,
}

impl Matcher {
    pub(super) fn new(
        pattern: Pattern,
        direction: SearchDirection,
        origin: FileOffset,
        even: bool,
    ) -> Self {
        Self {
            pattern,
            direction,
            origin: origin.get(),
            even,
            window: None,
            hit: None,
        }
    }

    pub(super) fn hit(&self) -> Option<FileRange> {
        self.hit
    }

    pub(super) fn decoder_index_position(&self) -> Option<DecoderIndexPosition> {
        let window = self.window.as_ref()?;
        window.seek.position(window.starts.start)
    }

    pub(super) fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
        scope: Range<u64>,
    ) -> Result<SearchProgress, Error> {
        if self.window.is_none() {
            let starts = match self.direction {
                SearchDirection::Forward => self.origin.max(scope.start)..scope.end,
                SearchDirection::Backward => {
                    self.backward_starts(scope.start, self.origin.saturating_add(1).min(scope.end))
                }
            };
            if starts.is_empty() {
                return Ok(SearchProgress::NotFound);
            }
            self.window = Some(self.window_for(starts, scope.end, document.len()));
        }
        let window = self.window.as_mut().expect("initialized above");
        let Some(decoder) = &mut window.decoder else {
            window.decoder =
                window
                    .seek
                    .step(document, self.pattern.id, window.starts.start, budget)?;
            return Ok(pending(window.starts.start));
        };
        if budget == 0 {
            return Ok(pending(decoder.offset()));
        }
        let offset = decoder.offset();
        let count = (window.read_end - offset).min(budget.min(MAX_READ_BYTES) as u64) as usize;
        let mut bytes = vec![0; count];
        if document.read_at(FileOffset::new(offset), &mut bytes)? != count {
            return Err(Error::Analysis(
                "ISO-2022-JP search lost source bytes".into(),
            ));
        }
        let eof = offset + count as u64 == document.len();
        let progress = decoder
            .feed_with(&bytes, eof, MAX_DECODE_UNITS, |unit| {
                if self.direction == SearchDirection::Backward || window.matches.hit.is_none() {
                    window.matches.advance(
                        &self.pattern,
                        &window.starts,
                        scope.end,
                        self.even,
                        unit,
                    );
                }
            })
            .map_err(|error| Error::Analysis(error.to_string()))?;

        let window_finished = decoder.offset() == window.read_end && (!eof || progress.finished);
        if (window_finished || self.direction == SearchDirection::Forward)
            && let Some(hit) = window.matches.hit
        {
            self.hit = Some(hit);
            return Ok(SearchProgress::Found(hit.offset));
        }
        if !window_finished {
            return Ok(pending(decoder.offset()));
        }
        let before = window.starts.start;
        if self.direction == SearchDirection::Forward || before == scope.start {
            return Ok(SearchProgress::NotFound);
        }
        let starts = self.backward_starts(scope.start, before);
        let next = starts.start;
        self.window = Some(self.window_for(starts, scope.end, document.len()));
        Ok(pending(next))
    }

    fn backward_starts(&self, first: u64, before: u64) -> Range<u64> {
        first.max(before.saturating_sub(MAX_READ_BYTES as u64))..before
    }

    fn window_for(&self, starts: Range<u64>, scope_end: u64, document_len: u64) -> Window {
        // A character consumes at most two bytes. Between characters one
        // three-byte designation can be valid. Consecutive designations emit
        // a malformed unit and break a match. Read six more bytes to settle
        // the decoder's ownership at the edge without treating a scope as EOF.
        let span = 5 * self.pattern.chars.len() as u64;
        let read_end = starts
            .end
            .saturating_add(span)
            .min(scope_end)
            .saturating_add(6)
            .min(document_len);
        Window {
            starts,
            read_end,
            seek: DecoderSeek::default(),
            decoder: None,
            matches: Matches::default(),
        }
    }
}

impl Matches {
    fn advance(
        &mut self,
        pattern: &Pattern,
        starts: &Range<u64>,
        end: u64,
        even: bool,
        unit: DecodedUnit,
    ) {
        if unit.source.start < starts.start || unit.source.end > end || !unit.is_valid() {
            self.matched = 0;
            self.positions.clear();
            return;
        }
        if unit.status == DecodeStatus::Control {
            return;
        }
        for character in unit.text.chars() {
            if self.positions.len() == pattern.chars.len() {
                self.positions.pop_front();
            }
            self.positions.push_back(unit.source.start);
            self.matched = prefix_match(&pattern.chars, &pattern.prefixes, self.matched, character);
            if self.matched == pattern.chars.len() {
                self.matched = pattern.prefixes[self.matched - 1];
                let start = self.positions[0];
                if starts.contains(&start) && (!even || start.is_multiple_of(2)) {
                    self.hit = Some(FileRange {
                        offset: FileOffset::new(start),
                        len: unit.source.end - start,
                    });
                }
            }
        }
    }
}

fn pending(next: u64) -> SearchProgress {
    SearchProgress::Pending {
        next: FileOffset::new(next),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Editor, MemorySource, Search, SearchRepeat, SearchStream};
    use std::{cell::Cell, io};

    fn query(text: &str) -> SearchRequest {
        SearchRequest::encoded(
            text.into(),
            EncodingId::resolve("iso-2022-jp").unwrap(),
            SearchCase::Exact,
        )
        .unwrap()
    }

    fn span(start: u64, len: u64) -> FileRange {
        FileRange {
            offset: FileOffset::new(start),
            len,
        }
    }

    fn find(bytes: &[u8], request: &SearchRequest, from: u64, budget: usize) -> Option<FileRange> {
        let mut document = Document::new(MemorySource::new(bytes.to_vec()));
        let mut search =
            Search::from_request(request, FileOffset::new(from), document.generation());
        for _ in 0..bytes.len() * 4 + 8 {
            if !matches!(
                search.step(&mut document, budget).unwrap(),
                SearchProgress::Pending { .. }
            ) {
                return search.match_range();
            }
        }
        panic!("the finite fixture should have completed");
    }

    #[test]
    fn exact_decoded_search_spans_ascii_roman_katakana_and_both_jis_designations() {
        let first = b"A\x1b(J\\\x1b(I1\x1b$B$\"\x1b(BZ";
        let second = b"A\x1b(J\\\x1b(I1\x1b$@$\"\x1b(BZ";
        let bytes = [first.as_slice(), second.as_slice()].concat();
        let offset = FileOffset::new(first.len() as u64);
        for budget in 1..=12 {
            let mut request = query("A¥ｱあZ");
            assert_eq!(
                find(&bytes, &request, 0, budget),
                Some(span(0, first.len() as u64))
            );
            request.direction = SearchDirection::Backward;
            assert_eq!(
                find(&bytes, &request, bytes.len() as u64 - 1, budget),
                Some(span(offset.get(), second.len() as u64))
            );
            request.scope = Some(FileOffset::new(0)..offset);
            assert_eq!(
                find(&bytes, &request, bytes.len() as u64 - 1, budget),
                Some(span(0, first.len() as u64))
            );
            request.scope = Some(FileOffset::new(1)..offset);
            assert_eq!(find(&bytes, &request, bytes.len() as u64 - 1, budget), None);
        }
    }

    #[test]
    fn repeated_results_use_the_actual_width_and_survive_canceled_review() {
        let bytes = b"Z\x1b(JQZQZ\x1b(BQ";
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.to_vec())), true);
        editor.start_search(query("ZQ").with_non_overlapping_forward_repeat());
        let scan = |editor: &mut Editor<MemorySource>| {
            while matches!(
                editor.scan_search(1).unwrap(),
                Some(SearchProgress::Pending { .. })
            ) {}
        };
        scan(&mut editor);
        assert_eq!(editor.last_search_match(), None);
        editor.accept_search_result().unwrap();
        assert_eq!(editor.last_search_match(), Some(span(0, 5)));
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        scan(&mut editor);
        editor.cancel_search();
        assert_eq!(editor.last_search_match(), Some(span(0, 5)));
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        scan(&mut editor);
        editor.accept_search_result().unwrap();
        assert_eq!(editor.last_search_match(), Some(span(5, 2)));
        assert_eq!(editor.repeat_search(), SearchRepeat::Started);
        scan(&mut editor);
        editor.accept_search_result().unwrap();
        assert_eq!(editor.last_search_match(), Some(span(7, 5)));

        let mut document = Document::new(MemorySource::new(bytes.to_vec()));
        let mut stream = SearchStream::new(query("ZQ"), document.len(), document.generation());
        let mut hits = Vec::new();
        loop {
            match stream.step(&mut document, 1).unwrap() {
                SearchProgress::Found(_) => hits.push(stream.last_match_range().unwrap()),
                SearchProgress::Pending { .. } => (),
                SearchProgress::NotFound => break,
                SearchProgress::Counted(_) | SearchProgress::DifferentByteMiss { .. } => {
                    unreachable!()
                }
            }
        }
        assert_eq!(hits, [span(0, 5), span(5, 2), span(7, 5)]);
    }

    #[test]
    fn malformed_adjacent_and_truncated_sequences_do_not_join_matches() {
        let bytes = b"Z\x1b(J\x1b(BQZ\x1b(JQZ\x1b(";
        for budget in 1..=8 {
            let mut request = query("ZQ");
            assert_eq!(find(bytes, &request, 0, budget), Some(span(8, 5)));
            request.scope = Some(FileOffset::new(0)..FileOffset::new(8));
            assert_eq!(find(bytes, &request, 0, budget), None);
            assert_eq!(find(bytes, &query("Z("), 0, budget), None);
            assert_eq!(find(bytes, &query("\u{fffd}"), 0, budget), None);
        }
    }

    #[test]
    fn backward_windows_find_a_match_crossing_the_window_start_boundary() {
        let mut bytes = vec![b'X'; MAX_READ_BYTES + 18];
        bytes[16..21].copy_from_slice(b"Z\x1b(JQ");
        let mut request = query("ZQ");
        request.direction = SearchDirection::Backward;
        assert_eq!(
            find(&bytes, &request, bytes.len() as u64 - 1, 257),
            Some(span(16, 5))
        );
    }

    #[test]
    fn distant_selected_search_respects_each_input_budget() {
        const BASE: u64 = (1 << 32) + 0x100;
        const BYTES: &[u8] = b"\x1b(BZ\x1b(JQ";
        struct SparseSource(Cell<usize>);
        impl ByteSource for SparseSource {
            fn len(&self) -> u64 {
                1 << 40
            }

            fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
                if offset.get() < BASE - 8 {
                    return Err(io::Error::other(
                        "the sparse fixture must not replay its prefix",
                    ));
                }
                self.0.set(self.0.get() + output.len());
                for (index, byte) in output.iter_mut().enumerate() {
                    let position = offset.get() + index as u64;
                    *byte = position
                        .checked_sub(BASE)
                        .and_then(|index| BYTES.get(index as usize))
                        .copied()
                        .unwrap_or(b'X');
                }
                Ok(output.len())
            }
        }
        let mut document = Document::new(SparseSource(Cell::new(0)));
        let mut request = query("ZQ");
        request.direction = SearchDirection::Backward;
        request.scope = Some(FileOffset::new(BASE + 3)..FileOffset::new(BASE + 8));
        let mut search =
            Search::from_request(&request, FileOffset::new(BASE + 7), document.generation());
        for _ in 0..8 {
            document.source().0.set(0);
            let progress = search.step(&mut document, 7).unwrap();
            assert!(document.source().0.get() <= 7);
            if !matches!(progress, SearchProgress::Pending { .. }) {
                break;
            }
        }
        assert_eq!(search.match_range(), Some(span(BASE + 3, 5)));
    }

    #[test]
    fn a_generation_change_rejects_an_unpublished_decoded_match() {
        let mut editor = Editor::new(Document::new(MemorySource::new(b"Z\x1b(JQ".to_vec())), true);
        editor.start_search(query("ZQ"));
        for _ in 0..12 {
            if matches!(
                editor.scan_search(1).unwrap(),
                Some(SearchProgress::Found(_))
            ) {
                break;
            }
        }
        editor
            .document_mut()
            .overwrite(FileOffset::new(0), b"Y")
            .unwrap();
        assert!(matches!(
            editor.accept_search_result(),
            Err(Error::StaleSearch { .. })
        ));
        assert_eq!(editor.last_search_match(), None);
        assert_eq!(editor.cursor(), FileOffset::new(0));
    }
}
