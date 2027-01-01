//! Strict native queries. Raw-byte searches deliberately remain separate.

use super::{SearchCase, SearchFold, SearchRequest, Utf16Alignment};
use crate::Error;
use crate::encoding::{self, CodecBackend, EncodingId};
use crate::formats::Endian;
use std::sync::Arc;

impl SearchRequest {
    /// Encode a text query exactly in a native profile. The case policy folds
    /// ASCII letters only; it is not Unicode full case folding or a locale rule.
    pub fn encoded(text: String, id: EncodingId, case: SearchCase) -> Result<Self, Error> {
        if id.is_stateful() && id.profile().capabilities.search {
            return Self::stateful(&text, id, case);
        }
        if text.len() > super::MAX_SEARCH_PATTERN_BYTES * 4 {
            return Err(super::pattern_limit());
        }
        let bytes =
            encoding::encode(id, &text).map_err(|error| Error::Analysis(error.to_string()))?;
        let units: Vec<_> = bytes.into_iter().map(Some).collect();
        Self::native_units(&units, id, case)
    }

    /// Preserve the source byte field and whole-byte wildcards while applying
    /// the selected native code-unit alignment and named ASCII case policy.
    pub fn native_units(
        bytes: &[Option<u8>],
        id: EncodingId,
        case: SearchCase,
    ) -> Result<Self, Error> {
        if id.is_stateful() {
            return Err(Error::Unavailable(
                "Use decoded Text for literal ISO-2022-JP queries or Hex for byte patterns",
            ));
        }
        if bytes.len() > super::MAX_SEARCH_PATTERN_BYTES {
            return Err(super::pattern_limit());
        }
        if !id.profile().capabilities.search {
            return Err(Error::Unavailable(
                "this codec requires a source checkpoint for text search; use raw byte search",
            ));
        }
        let (fold, alignment) = match id.profile().backend {
            CodecBackend::Ascii | CodecBackend::Utf8 => (
                if case == SearchCase::Exact {
                    SearchFold::Exact
                } else {
                    SearchFold::Ascii
                },
                1,
            ),
            CodecBackend::SingleByte(_) => {
                let fold = if case == SearchCase::Exact {
                    SearchFold::Exact
                } else {
                    let mut map = std::array::from_fn(|byte| byte as u8);
                    for byte in 0..=u8::MAX {
                        if let Some(character) = encoding::decode_byte(id, byte)
                            && character.is_ascii_uppercase()
                            && let Some(lower) =
                                encoding::encode_char(id, character.to_ascii_lowercase())
                        {
                            map[usize::from(byte)] = lower;
                        }
                    }
                    SearchFold::Map(Arc::new(map))
                };
                (fold, 1)
            }
            CodecBackend::Utf16Le => (
                SearchFold::Utf16 {
                    endian: Endian::Little,
                    alignment: Utf16Alignment::Even,
                    case,
                },
                2,
            ),
            CodecBackend::Utf16Be | CodecBackend::Utf16Bom => (
                SearchFold::Utf16 {
                    endian: Endian::Big,
                    alignment: Utf16Alignment::Even,
                    case,
                },
                2,
            ),
            CodecBackend::Utf32Le => (
                SearchFold::Utf32 {
                    endian: Endian::Little,
                    case,
                },
                4,
            ),
            CodecBackend::Utf32Be | CodecBackend::Utf32Bom => (
                SearchFold::Utf32 {
                    endian: Endian::Big,
                    case,
                },
                4,
            ),
            CodecBackend::MultiByte(_) | CodecBackend::EncodingRs(_) => {
                if case != SearchCase::Exact {
                    return Err(Error::Unavailable(
                        "multibyte native text search currently requires exact case",
                    ));
                }
                (SearchFold::NativeBoundary(id), 1)
            }
        };
        if !bytes.len().is_multiple_of(alignment) {
            return Err(Error::InvalidPattern("the native query splits a code unit"));
        }
        let folded;
        let bytes = if alignment > 1 && case == SearchCase::AsciiInsensitive {
            folded = fold_unicode_mask(bytes, alignment, &fold)?;
            &folded
        } else {
            bytes
        };
        let pattern = super::HexSearchPattern::from_whole_bytes(bytes)?;
        Ok(Self::with_hex(&pattern, fold))
    }
}

fn fold_unicode_mask(
    bytes: &[Option<u8>],
    width: usize,
    fold: &SearchFold,
) -> Result<Vec<Option<u8>>, Error> {
    let little = matches!(
        fold,
        SearchFold::Utf16 {
            endian: Endian::Little,
            ..
        } | SearchFold::Utf32 {
            endian: Endian::Little,
            ..
        }
    );
    let low = if little { 0 } else { width - 1 };
    let mut folded = bytes.to_vec();
    for word in folded.chunks_mut(width) {
        let Some(byte) = word[low] else { continue };
        let known_ascii = word
            .iter()
            .enumerate()
            .all(|(index, value)| index == low || *value == Some(0));
        if known_ascii {
            word[low] = Some(byte.to_ascii_lowercase());
        } else if byte.is_ascii_alphabetic()
            && word
                .iter()
                .enumerate()
                .all(|(index, value)| index == low || value.is_none_or(|value| value == 0))
        {
            // A wildcard high byte can describe either ASCII or a non-ASCII
            // scalar whose low byte happens to be a letter. Folding only the
            // low byte would change that mask's meaning. Require an explicit
            // exact query or a whole-code-unit wildcard in this ambiguous case.
            return Err(Error::InvalidPattern(
                "case-insensitive Unicode masks require known high bytes; use exact case or wildcard the whole code unit",
            ));
        }
    }
    Ok(folded)
}

pub(super) fn valid_boundaries<S: crate::ByteSource>(
    document: &mut crate::Document<S>,
    mut decoder: encoding::Decoder,
    start: u64,
    width: u64,
) -> Result<bool, Error> {
    let end = start
        .checked_add(width)
        .ok_or(Error::InvalidPattern("native search range overflow"))?;
    let length = usize::try_from((document.len() - start).min(width + 4))
        .map_err(|_| super::pattern_limit())?;
    let mut bytes = vec![0; length];
    let read = document.read_at(crate::FileOffset::new(start), &mut bytes)?;
    bytes.truncate(read);
    let mut at = start;
    let mut valid = true;
    decoder
        .feed_with(
            &bytes,
            start + read as u64 == document.len(),
            super::MAX_SEARCH_PATTERN_BYTES + 4,
            |unit| {
                if unit.source.start >= end {
                    return;
                }
                valid &= unit.is_valid() && unit.source.start == at && unit.source.end <= end;
                at = unit.source.end;
            },
        )
        .map_err(|error| Error::Analysis(error.to_string()))?;
    Ok(valid && at == end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Command, Document, Editor, FileOffset, MemorySource, SearchDirection, SearchProgress,
    };

    fn find(
        bytes: Vec<u8>,
        mut request: SearchRequest,
        start: u64,
        budget: usize,
        backward: bool,
    ) -> SearchProgress {
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes)), true);
        editor
            .dispatch(Command::Goto(FileOffset::new(start)))
            .unwrap();
        if backward {
            request.direction = SearchDirection::Backward;
        }
        editor.start_search(request);
        loop {
            let progress = editor.step_search(budget).unwrap().expect("active search");
            if !matches!(progress, SearchProgress::Pending { .. }) {
                return progress;
            }
        }
    }

    #[test]
    fn cold_cjk_search_indexes_context_before_accepting_a_character_boundary() {
        let id = encoding::resolve("whatwg-shift-jis").unwrap();
        let target = 2 * encoding::MAX_SEEK_BYTES + 6;
        // A6 is a trail byte inside each え and a complete ｦ at the end.
        let mut bytes = b"\x82\xa6".repeat(target / 2);
        bytes.push(0xa6);
        let origin = FileOffset::new((target - 3) as u64);
        let mut editor = Editor::new(Document::new(MemorySource::new(bytes.clone())), true);
        editor.dispatch(Command::Goto(origin)).unwrap();
        let request = SearchRequest::encoded("ｦ".into(), id, SearchCase::Exact).unwrap();
        editor.start_search(request.clone());

        assert!(matches!(
            editor.step_search(4096).unwrap(),
            Some(SearchProgress::Pending { .. })
        ));
        let position = editor.search_decoder_index_position().unwrap();
        assert_eq!(position.target, origin.get());
        editor.step_search(4096).unwrap();
        assert_eq!(
            editor
                .search_decoder_index_position()
                .unwrap()
                .indexed_until,
            4096
        );
        assert!(editor.last_search_hit().is_none());
        editor.cancel_search();
        assert_eq!(editor.cursor(), origin);
        assert!(editor.search_decoder_index_position().is_none());

        editor.start_search(request);
        editor.step_search(4096).unwrap();
        editor.step_search(4096).unwrap();
        assert_eq!(
            editor
                .search_decoder_index_position()
                .unwrap()
                .indexed_until,
            8192
        );
        for _ in 0..128 {
            if !matches!(
                editor.step_search(4096).unwrap(),
                Some(SearchProgress::Pending { .. })
            ) {
                break;
            }
        }
        assert_eq!(
            editor.last_search_hit(),
            Some(FileOffset::new(target as u64))
        );
        assert_eq!(editor.cursor(), FileOffset::new(target as u64));
        assert_eq!(editor.document().source().as_slice(), bytes);
        assert!(!editor.document().is_dirty());
    }

    #[test]
    fn utf32_respects_absolute_alignment_and_chunk_boundary_case_folding() {
        for id in [EncodingId::UTF32LE, EncodingId::UTF32BE] {
            for budget in 1..=9 {
                let bytes = encoding::encode(id, "xxAb🙂Ztail").unwrap();
                for backward in [false, true] {
                    let request =
                        SearchRequest::encoded("aB🙂z".into(), id, SearchCase::AsciiInsensitive)
                            .unwrap();
                    let start = if backward { bytes.len() as u64 - 1 } else { 0 };
                    assert_eq!(
                        find(bytes.clone(), request, start, budget, backward),
                        SearchProgress::Found(FileOffset::new(8))
                    );
                }
                let mut unaligned = vec![0x7f];
                unaligned.extend(encoding::encode(id, "Ab🙂Z").unwrap());
                let request =
                    SearchRequest::encoded("Ab🙂Z".into(), id, SearchCase::Exact).unwrap();
                assert_eq!(
                    find(unaligned, request, 0, budget, false),
                    SearchProgress::NotFound
                );
            }
        }
    }

    #[test]
    fn ebcdic_ascii_case_is_semantic_not_a_raw_ascii_byte_operation() {
        let id = encoding::resolve("IBM037").unwrap();
        let request =
            SearchRequest::encoded("abc".into(), id, SearchCase::AsciiInsensitive).unwrap();
        assert_eq!(
            find(vec![0x00, 0xc1, 0xc2, 0xc3, 0x00], request, 0, 1, false),
            SearchProgress::Found(FileOffset::new(1))
        );
    }

    #[test]
    fn native_queries_reject_unmappable_and_partial_code_units() {
        assert!(SearchRequest::encoded("€".into(), EncodingId::ASCII, SearchCase::Exact).is_err());
        assert!(
            SearchRequest::native_units(
                &[Some(0x41), Some(0), Some(0)],
                EncodingId::UTF32LE,
                SearchCase::Exact
            )
            .is_err()
        );
        let latin1 = encoding::resolve("iso-8859-1").unwrap();
        assert!(SearchRequest::encoded("€".into(), latin1, SearchCase::Exact).is_err());
    }

    #[test]
    fn multibyte_query_skips_trail_byte_matches_in_both_directions() {
        // CP932 81 41 is IDEOGRAPHIC COMMA; its trail byte is ASCII 'A'.
        let id = encoding::resolve("windows-932").unwrap();
        for budget in 1..=7 {
            for backward in [false, true] {
                let request = SearchRequest::encoded("A".into(), id, SearchCase::Exact).unwrap();
                let bytes = vec![0x81, 0x41, 0, 0x41, 0, 0x81, 0x41];
                assert_eq!(
                    find(
                        bytes,
                        request,
                        if backward { 6 } else { 0 },
                        budget,
                        backward
                    ),
                    SearchProgress::Found(FileOffset::new(3))
                );
            }
        }
    }

    #[test]
    fn native_unicode_masks_fold_complete_letters_in_both_directions() {
        for id in [
            EncodingId::UTF16LE,
            EncodingId::UTF16BE,
            EncodingId::UTF32LE,
            EncodingId::UTF32BE,
        ] {
            let width = if matches!(id, EncodingId::UTF16LE | EncodingId::UTF16BE) {
                2
            } else {
                4
            };
            let mut pattern: Vec<_> = encoding::encode(id, "AbQZ")
                .unwrap()
                .into_iter()
                .map(Some)
                .collect();
            pattern[2 * width..3 * width].fill(None);
            for budget in 1..=7 {
                for backward in [false, true] {
                    let request =
                        SearchRequest::native_units(&pattern, id, SearchCase::AsciiInsensitive)
                            .unwrap();
                    let bytes = encoding::encode(id, "xabRz").unwrap();
                    let start = if backward { bytes.len() as u64 - 1 } else { 0 };
                    assert_eq!(
                        find(bytes, request, start, budget, backward),
                        SearchProgress::Found(FileOffset::new(width as u64)),
                        "{id} budget {budget} backward {backward}"
                    );
                }
            }
        }
        let ambiguous = [Some(b'A'), None, Some(0), Some(0)];
        assert!(
            SearchRequest::native_units(
                &ambiguous,
                EncodingId::UTF32LE,
                SearchCase::AsciiInsensitive
            )
            .is_err()
        );
        assert!(
            SearchRequest::native_units(&ambiguous, EncodingId::UTF32LE, SearchCase::Exact).is_ok()
        );
    }

    #[test]
    fn native_boundary_io_retry_preserves_the_pending_candidate() {
        struct RetrySource {
            reads: usize,
        }
        impl crate::ByteSource for RetrySource {
            fn len(&self) -> u64 {
                3
            }
            fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> std::io::Result<usize> {
                self.reads += 1;
                if self.reads == 2 {
                    return Err(std::io::Error::other("one failed boundary read"));
                }
                let count = output.len().min(3 - offset.get() as usize);
                output[..count].fill(b'A');
                Ok(count)
            }
        }
        for direction in [SearchDirection::Forward, SearchDirection::Backward] {
            let mut document = Document::new(RetrySource { reads: 0 });
            let mut request = SearchRequest::encoded(
                "AAA".into(),
                encoding::resolve("windows-932").unwrap(),
                SearchCase::Exact,
            )
            .unwrap();
            request.direction = direction;
            let start = if direction == SearchDirection::Forward {
                0
            } else {
                2
            };
            let mut search =
                super::super::Search::from_request(&request, FileOffset::new(start), 0);
            // The scan consumes the whole budget; the candidate survives the
            // yield and a subsequent I/O failure during boundary validation.
            assert_eq!(
                search.step(&mut document, 3).unwrap(),
                SearchProgress::Pending {
                    next: FileOffset::new(0),
                }
            );
            assert!(search.step(&mut document, 3).is_err());
            assert_eq!(
                search.step(&mut document, 3).unwrap(),
                SearchProgress::Found(FileOffset::new(0))
            );
        }
    }
}
