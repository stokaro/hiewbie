//! Replace every match of a hexadecimal pattern as one change.

use crate::{
    ByteSource, Document, Error, FileOffset, HexSearchPattern, LiteralReplacement,
    MAX_PATCH_RANGES, MAX_SEARCH_PATTERN_BYTES, SearchProgress, SearchRequest, SearchStream,
};

/// What to find, and the bytes to put there.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HexReplacement {
    find: HexSearchPattern,
    /// `None` keeps the byte that is there.
    with: Vec<Option<u8>>,
}

impl HexReplacement {
    /// Parse hexadecimal bytes. `?` in `find` matches any digit, and `??` in `with`
    /// keeps the byte that was found, so it needs as many bytes as `find` has.
    /// An empty `with` deletes the match.
    pub fn parse(find: &str, with: &str) -> Result<Self, Error> {
        let find = HexSearchPattern::parse(find)?;
        let with = if with.trim_ascii().is_empty() {
            Vec::new()
        } else {
            HexSearchPattern::parse(with)?
                .whole_bytes()
                .ok_or(Error::InvalidPattern(
                    "the replacement accepts whole bytes and ??, not half of a byte",
                ))?
        };
        if with.contains(&None) && with.len() != find.width() {
            return Err(Error::InvalidPattern(
                "?? keeps a byte, so the replacement needs the length of the pattern",
            ));
        }
        Ok(Self { find, with })
    }
}

/// The search for all matches in one document. It changes nothing.
#[derive(Debug)]
pub struct HexReplacementScan {
    replacement: HexReplacement,
    stream: SearchStream,
    matches: Vec<LiteralReplacement>,
    complete: bool,
}

impl HexReplacementScan {
    #[must_use]
    pub fn new<S: ByteSource>(replacement: HexReplacement, document: &Document<S>) -> Self {
        let request = SearchRequest::hex(&replacement.find).with_non_overlapping_forward_repeat();
        Self {
            stream: SearchStream::new(request, document.len(), document.generation()),
            replacement,
            matches: Vec::new(),
            complete: false,
        }
    }

    /// Search at most `budget` bytes. Returns true when all matches are known.
    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<bool, Error> {
        if self.complete {
            return Ok(true);
        }
        match self.stream.step(document, budget)? {
            SearchProgress::Found(offset) => self.add(document, offset)?,
            SearchProgress::NotFound => self.complete = true,
            _ => {}
        }
        Ok(self.complete)
    }

    fn add<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        offset: FileOffset,
    ) -> Result<(), Error> {
        if self.matches.len() == MAX_PATCH_RANGES {
            return Err(Error::LimitExceeded {
                resource: "matches in one file",
                limit: MAX_PATCH_RANGES,
            });
        }
        let width = self.replacement.find.width();
        let with = &self.replacement.with;
        let bytes = if with.contains(&None) {
            let mut found = [0; MAX_SEARCH_PATTERN_BYTES];
            let found = &mut found[..width];
            if document.read_at(offset, found)? != width {
                return Err(Error::Analysis("the file ended inside a match".into()));
            }
            with.iter()
                .zip(&*found)
                .map(|(byte, found)| byte.unwrap_or(*found))
                .collect()
        } else {
            with.iter().copied().flatten().collect()
        };
        self.matches.push(LiteralReplacement {
            offset,
            removed: width as u64,
            bytes,
        });
        Ok(())
    }

    /// The matches in file order.
    #[must_use]
    pub fn matches(&self) -> &[LiteralReplacement] {
        &self.matches
    }

    /// Replace all matches of a complete scan as one change of a document without
    /// other changes. After an error the document has none either.
    pub fn apply<S: ByteSource>(&self, document: &mut Document<S>) -> Result<(), Error> {
        if !self.complete || document.is_dirty() {
            return Err(Error::Unavailable(
                "All matches of an unchanged file are needed to replace them",
            ));
        }
        let keeps_length = |item: &LiteralReplacement| item.removed == item.bytes.len() as u64;
        if !self.matches.iter().all(keeps_length) {
            return document.replace_many_literal(&self.matches).map(drop);
        }
        // Thousands of matches do not fit in the history one by one.
        let written = self
            .matches
            .iter()
            .try_for_each(|item| document.overwrite_bulk(item.offset, &item.bytes));
        document.finish_bulk();
        if written.is_err() && document.is_dirty() {
            document.undo()?;
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemorySource;

    fn replaced(bytes: &[u8], find: &str, with: &str) -> (usize, Vec<u8>) {
        let replacement = HexReplacement::parse(find, with).unwrap();
        let mut document = Document::new(MemorySource::new(bytes.to_vec()));
        let mut scan = HexReplacementScan::new(replacement, &document);
        assert!(scan.apply(&mut document).is_err());
        while !scan.step(&mut document, 3).unwrap() {}
        scan.apply(&mut document).unwrap();
        let result = content(&mut document);
        if document.is_dirty() {
            document.undo().unwrap();
            assert!(!document.is_dirty());
            assert_eq!(content(&mut document), bytes);
        }
        (scan.matches().len(), result)
    }

    fn content(document: &mut Document<MemorySource>) -> Vec<u8> {
        let mut result = vec![0; document.len() as usize];
        let mut end = 0;
        for chunk in result.chunks_mut(crate::MAX_READ_BYTES) {
            end += document.read_at(FileOffset::new(end), chunk).unwrap() as u64;
        }
        assert_eq!(end, document.len());
        result
    }

    #[test]
    fn a_kept_byte_has_the_value_of_its_own_match() {
        assert_eq!(
            replaced(&[0x74, 5, 0x48, 0, 0x74, 9, 0x48], "74 ?? 48", "EB ?? 90"),
            (2, vec![0xEB, 5, 0x90, 0, 0xEB, 9, 0x90])
        );
    }

    #[test]
    fn a_match_starts_after_the_end_of_the_one_before() {
        assert_eq!(
            replaced(&[1; 5], "01 01", "02 03"),
            (2, vec![2, 3, 2, 3, 1])
        );
        assert_eq!(replaced(&[1; 5], "01 01", "02"), (2, vec![2, 2, 1]));
        assert_eq!(replaced(&[1, 2, 1, 2], "0102", ""), (2, vec![]));
        assert_eq!(replaced(&[1, 2], "01", "03 04 05"), (1, vec![3, 4, 5, 2]));
    }

    #[test]
    fn no_match_and_an_empty_file_change_nothing() {
        assert_eq!(replaced(&[1, 2], "03", "04"), (0, vec![1, 2]));
        assert_eq!(replaced(&[], "03", "04"), (0, vec![]));
    }

    #[test]
    fn a_replacement_that_has_no_meaning_is_refused() {
        for (find, with) in [
            ("", "00"),
            ("9", "00"),
            ("90", "?0"),
            ("90 90", "??"),
            ("90", "0"),
        ] {
            assert!(
                HexReplacement::parse(find, with).is_err(),
                "{find:?} {with:?}"
            );
        }
    }

    #[test]
    fn a_failure_leaves_no_change() {
        // 65,536 matches of 17 bytes are more than the document keeps.
        let bytes = [1; 17].repeat(MAX_PATCH_RANGES);
        let mut document = Document::new(MemorySource::new(bytes.clone()));
        let replacement = HexReplacement::parse(&"01".repeat(17), &"02".repeat(17)).unwrap();
        let mut scan = HexReplacementScan::new(replacement, &document);
        while !scan.step(&mut document, crate::MAX_READ_BYTES).unwrap() {}
        assert_eq!(scan.matches().len(), MAX_PATCH_RANGES);
        assert!(scan.apply(&mut document).is_err());
        assert!(!document.is_dirty());
        assert_eq!(content(&mut document), bytes);
    }

    #[test]
    fn many_matches_are_one_change() {
        let bytes = [1, 0].repeat(20_000);
        assert_eq!(
            replaced(&bytes, "01", "02"),
            (20_000, [2, 0].repeat(20_000))
        );
    }

    #[test]
    fn too_many_matches_stop_the_search() {
        let mut document = Document::new(MemorySource::new(vec![0; MAX_PATCH_RANGES + 1]));
        let replacement = HexReplacement::parse("00", "01").unwrap();
        let mut scan = HexReplacementScan::new(replacement, &document);
        let error = loop {
            match scan.step(&mut document, crate::MAX_READ_BYTES) {
                Ok(complete) => assert!(!complete),
                Err(error) => break error,
            }
        };
        assert!(matches!(error, Error::LimitExceeded { .. }), "{error}");
    }
}
