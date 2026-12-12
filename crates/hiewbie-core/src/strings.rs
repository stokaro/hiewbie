//! Incremental, byte-addressed string collection over one logical document generation.

use crate::codepage::{LegacyCodePage, cp437, cp866};
use crate::encoding::{DecodeStatus, Decoder, EncodingId};
use crate::formats::{Endian, FileRange};
use crate::translation::TranslationTable;
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};
use std::{collections::VecDeque, fmt, ops::Range, sync::Arc};

mod hiew;
pub use hiew::HiewStringType;
use hiew::{HiewScan, ReadAhead};
mod store;
pub use store::{StringStore, StringStoreProgress};

const PAGE_HITS: usize = 512;
const PAGE_HISTORY: usize = 32;
const PREVIEW_CHARS: usize = 160;
const FILTER_WINDOW: usize = 1000;
pub const MAX_STRING_FILTER_CHARS: usize = 128;
pub const MIN_STRING_CHARS: u64 = 4;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum StringEncoding {
    #[default]
    Ascii,
    Cp437,
    Cp866,
    Utf8,
    Utf16Le,
    Utf16Be,
    /// A HIEW 8.63 collection type, which may combine more than one encoding.
    Hiew(HiewStringType),
    /// An exact, versioned native codec shared by every frontend.
    Native(EncodingId),
    /// The active Text profile pairs code units by absolute file offset.
    AlignedUtf16 {
        endian: Endian,
        odd: bool,
        output_page: Option<LegacyCodePage>,
    },
    Xlt(Arc<TranslationTable>),
}

impl StringEncoding {
    pub const ALL: [Self; 6] = [
        Self::Ascii,
        Self::Cp437,
        Self::Cp866,
        Self::Utf8,
        Self::Utf16Le,
        Self::Utf16Be,
    ];
}

impl fmt::Display for StringEncoding {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Ascii => "ASCII",
            Self::Cp437 => "CP437",
            Self::Cp866 => "CP866",
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Hiew(kind) => kind.label(),
            Self::Native(id) => id.profile().name,
            Self::AlignedUtf16 {
                endian,
                odd,
                output_page,
            } => {
                let name = match (endian, output_page) {
                    (_, Some(_)) => "Unicode",
                    (Endian::Little, None) => "UTF-16LE",
                    (Endian::Big, None) => "UTF-16BE",
                };
                let alignment = if *odd { "Odd" } else { "Even" };
                return write!(out, "{name}/{alignment}");
            }
            Self::Xlt(table) => return write!(out, "{}", table.name()),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StringPolicy {
    #[default]
    Printable,
    Alphanumeric,
}

impl StringPolicy {
    fn accepts(self, character: char) -> bool {
        match self {
            Self::Alphanumeric => character.is_alphanumeric(),
            Self::Printable => {
                let value = u32::from(character);
                !character.is_control()
                    && !matches!(
                        character,
                        '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
                            | '\u{fdd0}'..='\u{fdef}' | '\u{e0000}'..='\u{e007f}'
                    )
                    && value & 0xffff < 0xfffe
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StringScope {
    #[default]
    File,
    Selection,
    Image,
    Range(FileRange),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StringRequest {
    pub encoding: StringEncoding,
    pub minimum: u64,
    pub scope: StringScope,
    pub policy: StringPolicy,
    /// Case-sensitive wildcard over at most the first 1,000 scalars.
    /// Empty input accepts every extracted run.
    pub filter: String,
}

impl Default for StringRequest {
    fn default() -> Self {
        Self {
            encoding: StringEncoding::Ascii,
            minimum: MIN_STRING_CHARS,
            scope: StringScope::File,
            policy: StringPolicy::Printable,
            filter: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct StringHit {
    pub range: FileRange,
    pub characters: u64,
    pub preview: String,
    /// The encoding of this row, including its alignment when applicable.
    pub encoding: StringEncoding,
    /// A complete zero terminator followed the run inside the scan scope.
    pub zero_terminated: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StringProgress {
    Scanning,
    More,
    Complete,
}

#[derive(Clone, Debug, Default)]
struct Run {
    start: u64,
    end: u64,
    chars: u64,
    prefix: String,
}

#[derive(Clone, Copy)]
struct Criteria<'a> {
    policy: StringPolicy,
    minimum: u64,
    filter: &'a [char],
    preview_limit: usize,
}

impl Run {
    fn push(&mut self, start: u64, end: u64, character: char, criteria: Criteria<'_>) {
        if self.chars == 0 {
            self.start = start;
        }
        let retain = if criteria.filter.is_empty() {
            criteria.preview_limit
        } else {
            FILTER_WINDOW.max(criteria.preview_limit)
        };
        if self.chars < retain as u64 {
            self.prefix.push(character);
        }
        self.chars += 1;
        self.end = end;
    }

    fn finish(
        &mut self,
        criteria: Criteria<'_>,
        encoding: &StringEncoding,
        zero_terminated: bool,
        minimum: u64,
    ) -> Option<StringHit> {
        let hit =
            (self.chars >= minimum && matches_filter(criteria.filter, &self.prefix)).then(|| {
                StringHit {
                    range: FileRange {
                        offset: FileOffset::new(self.start),
                        len: self.end - self.start,
                    },
                    characters: self.chars,
                    preview: self.prefix.chars().take(criteria.preview_limit).collect(),
                    encoding: encoding.clone(),
                    zero_terminated,
                }
            });
        self.chars = 0;
        self.prefix.clear();
        hit
    }
}

#[derive(Clone, Debug)]
struct DecodedScan {
    next: u64,
    run: Run,
    pending: Pending,
    native_seek: crate::encoding::DecoderSeek,
}

#[derive(Clone, Debug)]
enum Cursor {
    Decoded(DecodedScan),
    Hiew(Box<HiewScan>),
}

#[derive(Debug)]
pub struct StringScan {
    range: FileRange,
    generation: u64,
    end: u64,
    encoding: StringEncoding,
    policy: StringPolicy,
    minimum: u64,
    filter: Vec<char>,
    preview_limit: usize,
    cursor: Cursor,
    // Read-ahead is disposable. Page checkpoints only retain logical scan state.
    hiew_cache: Option<[ReadAhead; 3]>,
    hits: Vec<StringHit>,
    page: u64,
    history: VecDeque<Cursor>,
    page_start: Cursor,
    progress: StringProgress,
}

impl StringScan {
    pub(crate) fn new(
        request: &StringRequest,
        range: FileRange,
        generation: u64,
        length: u64,
    ) -> Result<Self, Error> {
        if generation == u64::MAX {
            return Err(Error::GenerationExhausted);
        }
        let first = range.offset.get();
        let end = first
            .checked_add(range.len)
            .filter(|end| *end <= length)
            .ok_or(Error::OutOfBounds {
                offset: first,
                length: range.len,
                document_len: length,
            })?;
        if request.minimum < MIN_STRING_CHARS {
            return Err(Error::InvalidPattern(
                "the minimum string length is below four",
            ));
        }
        if request
            .filter
            .chars()
            .take(MAX_STRING_FILTER_CHARS + 1)
            .count()
            > MAX_STRING_FILTER_CHARS
            || request.filter.chars().any(char::is_control)
        {
            return Err(Error::InvalidPattern(
                "the string filter is too long or contains controls",
            ));
        }
        let cursor = match request.encoding {
            StringEncoding::Hiew(kind) => Cursor::Hiew(Box::new(HiewScan::new(kind, first, end)?)),
            _ => {
                let next = match request.encoding {
                    StringEncoding::AlignedUtf16 { odd, .. }
                        if (first & 1 == 1) != odd && first < end =>
                    {
                        first + 1
                    }
                    _ => first,
                };
                Cursor::Decoded(DecodedScan {
                    next,
                    run: Run::default(),
                    pending: Pending::default(),
                    native_seek: Default::default(),
                })
            }
        };
        let hiew_cache = matches!(cursor, Cursor::Hiew(_)).then(Default::default);
        Ok(Self {
            range,
            generation,
            end,
            encoding: request.encoding.clone(),
            policy: request.policy,
            minimum: request.minimum,
            filter: request.filter.chars().collect(),
            preview_limit: PREVIEW_CHARS,
            page_start: cursor.clone(),
            cursor,
            hiew_cache,
            hits: Vec::new(),
            page: 1,
            history: VecDeque::new(),
            progress: StringProgress::Scanning,
        })
    }

    #[must_use]
    pub const fn range(&self) -> FileRange {
        self.range
    }

    #[must_use]
    pub const fn encoding(&self) -> &StringEncoding {
        &self.encoding
    }

    #[must_use]
    pub fn scanned(&self) -> u64 {
        let first = self.range.offset.get();
        match &self.cursor {
            Cursor::Decoded(decoded) => decoded.next - first,
            Cursor::Hiew(hiew) => hiew.scanned(first),
        }
    }

    /// Progress of decoder context indexing before the captured range.
    #[must_use]
    pub fn decoder_index_position(&self) -> Option<crate::encoding::DecoderIndexPosition> {
        match &self.cursor {
            Cursor::Decoded(scan) => scan.native_seek.position(scan.next),
            Cursor::Hiew(_) => None,
        }
    }

    #[must_use]
    pub const fn page(&self) -> u64 {
        self.page
    }

    #[must_use]
    pub const fn progress(&self) -> StringProgress {
        self.progress
    }

    #[must_use]
    pub fn hits(&self) -> &[StringHit] {
        &self.hits
    }

    pub(crate) fn check_generation(&self, actual: u64) -> Result<(), Error> {
        if actual == u64::MAX {
            return Err(Error::GenerationExhausted);
        }
        if self.generation == actual {
            Ok(())
        } else {
            Err(Error::StaleSearch {
                expected: self.generation,
                actual,
            })
        }
    }

    #[must_use]
    pub fn has_previous_page(&self) -> bool {
        !self.history.is_empty()
    }

    pub(crate) fn next_page(&mut self) -> bool {
        if self.progress != StringProgress::More {
            return false;
        }
        if self.history.len() == PAGE_HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(self.page_start.clone());
        self.page_start = self.cursor.clone();
        self.hits.clear();
        self.page += 1;
        self.progress = StringProgress::Scanning;
        true
    }

    pub(crate) fn previous_page(&mut self) -> bool {
        let Some(start) = self.history.pop_back() else {
            return false;
        };
        self.page_start = start;
        self.cursor = self.page_start.clone();
        self.hits.clear();
        self.page -= 1;
        self.progress = StringProgress::Scanning;
        true
    }

    pub(crate) fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<StringProgress, Error> {
        self.check_generation(document.generation())?;
        if self.progress != StringProgress::Scanning {
            return Ok(self.progress);
        }
        let budget = budget.min(MAX_READ_BYTES);
        let criteria = Criteria {
            policy: self.policy,
            minimum: self.minimum,
            filter: &self.filter,
            preview_limit: self.preview_limit,
        };
        let range = self.range.offset.get()..self.end;
        self.progress = match &mut self.cursor {
            Cursor::Decoded(decoded) => decoded.step(
                document,
                budget,
                range,
                &self.encoding,
                criteria,
                &mut self.hits,
            )?,
            Cursor::Hiew(hiew) => hiew.step(
                document,
                budget,
                self.end,
                criteria,
                self.hiew_cache
                    .as_mut()
                    .expect("HIEW scans retain read-ahead"),
                &mut self.hits,
            )?,
        };
        Ok(self.progress)
    }
}

fn read_strings<S: ByteSource>(
    document: &mut Document<S>,
    start: u64,
    bytes: &mut [u8],
) -> Result<(), Error> {
    if !bytes.is_empty() && document.read_at(FileOffset::new(start), bytes)? != bytes.len() {
        return Err(Error::OutOfBounds {
            offset: start,
            length: bytes.len() as u64,
            document_len: document.len(),
        });
    }
    Ok(())
}

impl DecodedScan {
    fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
        range: Range<u64>,
        encoding: &StringEncoding,
        criteria: Criteria<'_>,
        hits: &mut Vec<StringHit>,
    ) -> Result<StringProgress, Error> {
        if self.pending.native.is_none()
            && let StringEncoding::Native(id) = *encoding
        {
            self.pending.native = self.native_seek.step(document, id, self.next, budget)?;
            // Context and range scanning each get their own bounded step.
            if self.pending.native.is_none() || self.next != 0 {
                return Ok(StringProgress::Scanning);
            }
        }
        let len = (range.end - self.next).min(budget as u64) as usize;
        let mut bytes = vec![0; len];
        read_strings(document, self.next, &mut bytes)?;
        for byte in bytes {
            let at = self.next;
            self.next += 1;
            for unit in self
                .pending
                .units(encoding, byte, at)?
                .into_iter()
                .flatten()
            {
                self.collect(unit, &range, encoding, criteria, hits);
            }
            if hits.len() == PAGE_HITS {
                return Ok(
                    if self.next == range.end && self.run.chars < criteria.minimum {
                        StringProgress::Complete
                    } else {
                        StringProgress::More
                    },
                );
            }
        }
        if self.next == range.end {
            for unit in self.pending.finish_native()?.into_iter().flatten() {
                self.collect(unit, &range, encoding, criteria, hits);
            }
            // Incomplete UTF code units at EOF do not belong to the printable run.
            hits.extend(self.run.finish(criteria, encoding, false, criteria.minimum));
            return Ok(StringProgress::Complete);
        }
        Ok(StringProgress::Scanning)
    }

    fn collect(
        &mut self,
        unit: Unit,
        range: &Range<u64>,
        encoding: &StringEncoding,
        criteria: Criteria<'_>,
        hits: &mut Vec<StringHit>,
    ) {
        if unit.start < range.start || unit.end > range.end {
            hits.extend(self.run.finish(criteria, encoding, false, criteria.minimum));
            return;
        }
        if unit.control {
            return;
        }
        let Some(character) = unit.character else {
            hits.extend(self.run.finish(criteria, encoding, false, criteria.minimum));
            return;
        };
        if let StringEncoding::AlignedUtf16 {
            output_page: Some(page),
            ..
        } = encoding
        {
            let mut buffer = [0; 4];
            let projected = page
                .encode(character, &mut buffer)
                .iter()
                .copied()
                .map(|byte| page.glyph(byte));
            if !StringPolicy::Printable.accepts(character)
                || !projected
                    .clone()
                    .all(|glyph| criteria.policy.accepts(glyph))
            {
                hits.extend(self.run.finish(
                    criteria,
                    encoding,
                    character == '\0',
                    criteria.minimum,
                ));
                return;
            }
            for glyph in projected {
                self.run.push(unit.start, unit.end, glyph, criteria);
            }
        } else if criteria.policy.accepts(character) {
            self.run.push(unit.start, unit.end, character, criteria);
        } else {
            hits.extend(
                self.run
                    .finish(criteria, encoding, character == '\0', criteria.minimum),
            );
        }
    }
}

fn matches_filter(pattern: &[char], prefix: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    let text: Vec<char> = prefix.chars().take(FILTER_WINDOW).collect();
    let mut pattern_pos = 0;
    let mut text_pos = 0;
    let mut star = None;
    while text_pos < text.len() {
        match pattern.get(pattern_pos) {
            Some('*') => {
                pattern_pos += 1;
                star = Some((pattern_pos, text_pos));
            }
            Some(c) if *c == '?' || *c == text[text_pos] => {
                pattern_pos += 1;
                text_pos += 1;
            }
            _ => match star.as_mut() {
                Some((after_star, consumed)) => {
                    *consumed += 1;
                    pattern_pos = *after_star;
                    text_pos = *consumed;
                }
                None => return false,
            },
        }
    }
    pattern[pattern_pos..].iter().all(|&c| c == '*')
}

/// Incremental conversion of a marked source range to UTF-8.
/// Invalid input aborts the export so the caller can offer a raw-byte copy.
#[derive(Debug)]
pub struct TextUtf8Decoder {
    encoding: StringEncoding,
    pending: Pending,
    native_seek: crate::encoding::DecoderSeek,
    next: u64,
    end: u64,
    start: u64,
}

impl TextUtf8Decoder {
    pub fn new(encoding: StringEncoding, range: FileRange) -> Result<Self, Error> {
        let start = range.offset.get();
        let end = range.end().map_err(crate::analysis::analysis_error)?.get();
        if matches!(encoding, StringEncoding::Hiew(_)) {
            return Err(Error::InvalidPattern("select one encoding for text export"));
        }
        if matches!(encoding, StringEncoding::AlignedUtf16 { odd, .. } if (start & 1 == 1) != odd)
            || matches!(
                encoding,
                StringEncoding::Utf16Le
                    | StringEncoding::Utf16Be
                    | StringEncoding::AlignedUtf16 { .. }
            ) && !range.len.is_multiple_of(2)
        {
            return Err(Error::InvalidPattern(
                "the block splits an aligned UTF-16 word",
            ));
        }
        Ok(Self {
            encoding,
            pending: Pending::default(),
            native_seek: Default::default(),
            next: start,
            end,
            start,
        })
    }

    /// Capture the source context before a marked range. Stateful and multibyte
    /// selections cannot invent a new character boundary at the selection start.
    pub fn from_document<S: ByteSource>(
        encoding: StringEncoding,
        range: FileRange,
        document: &mut Document<S>,
    ) -> Result<Self, Error> {
        let mut result = Self::new(encoding, range)?;
        result.prepare_source(document)?;
        Ok(result)
    }

    /// Initialize source context with a single bounded seek.
    pub fn prepare_source<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
    ) -> Result<(), Error> {
        self.check_source_start()?;
        if let StringEncoding::Native(id) = self.encoding {
            self.pending.native = Some(crate::encoding::decoder_at(document, id, self.start)?);
            self.native_seek = Default::default();
        }
        Ok(())
    }

    /// Prepare a cold selection in bounded steps before reading its bytes.
    pub fn prepare_source_step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
    ) -> Result<bool, Error> {
        self.check_source_start()?;
        if let StringEncoding::Native(id) = self.encoding {
            if self.pending.native.is_none() {
                self.pending.native = self.native_seek.step(document, id, self.start, budget)?;
            }
            return Ok(self.pending.native.is_some());
        }
        Ok(true)
    }

    #[must_use]
    pub fn decoder_index_position(&self) -> Option<crate::encoding::DecoderIndexPosition> {
        self.native_seek.position(self.start)
    }

    fn check_source_start(&self) -> Result<(), Error> {
        if self.next != self.start {
            return Err(Error::InvalidPattern(
                "text export has already consumed source bytes",
            ));
        }
        Ok(())
    }

    /// Append UTF-8 for the next chunk. The caller must discard staged output on error.
    pub fn append(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<(), Error> {
        if input.len() > MAX_READ_BYTES {
            return Err(Error::LimitExceeded {
                resource: "text export chunk",
                limit: MAX_READ_BYTES,
            });
        }
        if input.len() as u64 > self.end - self.next {
            return Err(Error::InvalidPattern(
                "text export exceeds its source range",
            ));
        }
        for &byte in input {
            let at = self.next;
            self.next += 1;
            for unit in self
                .pending
                .units(&self.encoding, byte, at)?
                .into_iter()
                .flatten()
            {
                if !self.check_export_unit(unit)? {
                    continue;
                }
                let Some(character) = unit.character else {
                    return Err(Error::InvalidPattern(
                        "invalid text in the selected encoding; choose As Is for raw bytes",
                    ));
                };
                if let StringEncoding::AlignedUtf16 {
                    output_page: Some(page),
                    ..
                } = self.encoding
                    && !character.is_control()
                {
                    let mut encoded = [0; 4];
                    for &value in page.encode(character, &mut encoded) {
                        push_utf8(output, page.glyph(value));
                    }
                } else {
                    push_utf8(output, character);
                }
            }
        }
        if self.next == self.end {
            for unit in self.pending.finish_native()?.into_iter().flatten() {
                if !self.check_export_unit(unit)? {
                    continue;
                }
                let Some(character) = unit.character else {
                    return Err(Error::InvalidPattern(
                        "incomplete native text at the block boundary",
                    ));
                };
                push_utf8(output, character);
            }
        }
        Ok(())
    }

    fn check_export_unit(&self, unit: Unit) -> Result<bool, Error> {
        // A retained designation can belong entirely to the source context
        // before the selection. A designation crossing the selection boundary
        // must still be rejected, even though it produces no Unicode scalar.
        if unit.control && unit.end <= self.start {
            return Ok(false);
        }
        if unit.start < self.start || unit.end > self.end {
            return Err(Error::InvalidPattern("the block splits a native character"));
        }
        Ok(!unit.control)
    }

    pub fn finish(&self) -> Result<(), Error> {
        let mut pending = self.pending.clone();
        for unit in pending.finish_native()?.into_iter().flatten() {
            if self.check_export_unit(unit)? && unit.character.is_none() {
                return Err(Error::InvalidPattern(
                    "incomplete native text at the block boundary",
                ));
            }
        }
        if self.next != self.end
            || self.pending.utf8_len != 0
            || self.pending.first_byte.is_some()
            || self.pending.high.is_some()
        {
            return Err(Error::InvalidPattern(
                "incomplete text at the block boundary; choose As Is for raw bytes",
            ));
        }
        Ok(())
    }
}

fn push_utf8(output: &mut Vec<u8>, character: char) {
    output.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
}

#[derive(Clone, Copy)]
struct Unit {
    start: u64,
    end: u64,
    character: Option<char>,
    control: bool,
}

#[derive(Clone, Debug, Default)]
struct Pending {
    utf8: [u8; 4],
    utf8_len: usize,
    first_byte: Option<u8>,
    high: Option<u16>,
    native: Option<Decoder>,
}

impl Pending {
    fn units(
        &mut self,
        encoding: &StringEncoding,
        byte: u8,
        at: u64,
    ) -> Result<[Option<Unit>; 8], Error> {
        if let StringEncoding::Native(id) = encoding {
            let decoder = self.native.get_or_insert_with(|| Decoder::new(*id, at));
            return Self::native_units(decoder, &[byte], false);
        }
        let mut units = [None; 8];
        units[..2].copy_from_slice(&self.decode(encoding, byte, at));
        Ok(units)
    }

    fn finish_native(&mut self) -> Result<[Option<Unit>; 8], Error> {
        match self.native.as_mut() {
            Some(decoder) if decoder.finished() => Ok([None; 8]),
            Some(decoder) => Self::native_units(decoder, &[], true),
            None => Ok([None; 8]),
        }
    }

    fn native_units(
        decoder: &mut Decoder,
        bytes: &[u8],
        last: bool,
    ) -> Result<[Option<Unit>; 8], Error> {
        let mut units = [None; 8];
        let mut used = 0;
        let mut overflow = false;
        let progress = decoder
            .feed_with(bytes, last, 4, |decoded| {
                // Preserve state transitions until consumers have checked their
                // source spans. Export may begin inside a scalar-free escape.
                let control = decoded.status == DecodeStatus::Control;
                let mut append = |character| {
                    if let Some(slot) = units.get_mut(used) {
                        *slot = Some(Unit {
                            start: decoded.source.start,
                            end: decoded.source.end,
                            character,
                            control,
                        });
                        used += 1;
                    } else {
                        overflow = true;
                    }
                };
                if control {
                    append(None);
                } else if decoded.status.is_valid() {
                    for character in decoded.text.chars() {
                        append(Some(character));
                    }
                } else {
                    append(None);
                }
            })
            .map_err(|error| Error::Analysis(error.to_string()))?;
        if overflow || progress.consumed != bytes.len() {
            return Err(Error::InvalidPattern(
                "native string decoder exceeded its scalar budget",
            ));
        }
        Ok(units)
    }

    fn decode(&mut self, encoding: &StringEncoding, byte: u8, at: u64) -> [Option<Unit>; 2] {
        let scalar = match encoding {
            StringEncoding::Native(_) => {
                unreachable!("native codecs use the bounded shared decoder")
            }
            StringEncoding::Hiew(_) => {
                unreachable!("HIEW collection types use the mixed scanner")
            }
            StringEncoding::Ascii => byte.is_ascii().then_some(char::from(byte)),
            StringEncoding::Cp437 => Some(cp437(byte)),
            StringEncoding::Cp866 => Some(cp866(byte)),
            StringEncoding::Xlt(table) => {
                let output = table.output_map()[usize::from(byte)];
                Some(if output.is_ascii_control() {
                    char::from(output)
                } else {
                    table.glyph(byte)
                })
            }
            StringEncoding::Utf8 => return self.utf8(byte, at),
            StringEncoding::Utf16Le
            | StringEncoding::AlignedUtf16 {
                endian: Endian::Little,
                ..
            } => {
                return self.utf16(byte, at, true);
            }
            StringEncoding::Utf16Be
            | StringEncoding::AlignedUtf16 {
                endian: Endian::Big,
                ..
            } => {
                return self.utf16(byte, at, false);
            }
        };
        [
            Some(Unit {
                start: at,
                end: at + 1,
                character: scalar,
                control: false,
            }),
            None,
        ]
    }

    fn utf8(&mut self, byte: u8, at: u64) -> [Option<Unit>; 2] {
        let start = at - self.utf8_len as u64;
        self.utf8[self.utf8_len] = byte;
        self.utf8_len += 1;
        match std::str::from_utf8(&self.utf8[..self.utf8_len]) {
            Ok(text) => {
                self.utf8_len = 0;
                [
                    Some(Unit {
                        start,
                        end: at + 1,
                        character: text.chars().next(),
                        control: false,
                    }),
                    None,
                ]
            }
            Err(error) => {
                let Some(len) = error.error_len() else {
                    return [None, None];
                };
                let invalid = Some(Unit {
                    start,
                    end: start + len as u64,
                    character: None,
                    control: false,
                });
                let retry_last = len < self.utf8_len;
                self.utf8_len = 0;
                [
                    invalid,
                    if retry_last {
                        self.utf8(byte, at)[0]
                    } else {
                        None
                    },
                ]
            }
        }
    }

    fn utf16(&mut self, byte: u8, at: u64, little: bool) -> [Option<Unit>; 2] {
        let Some(first) = self.first_byte.take() else {
            self.first_byte = Some(byte);
            return [None, None];
        };
        let word = if little {
            u16::from_le_bytes([first, byte])
        } else {
            u16::from_be_bytes([first, byte])
        };
        let previous = self.high.take();
        let low = (0xdc00..=0xdfff).contains(&word);
        if let Some(high) = previous
            && low
        {
            let value = 0x10000 + (u32::from(high - 0xd800) << 10) + u32::from(word - 0xdc00);
            return [
                Some(Unit {
                    start: at - 3,
                    end: at + 1,
                    character: char::from_u32(value),
                    control: false,
                }),
                None,
            ];
        }
        let invalid = previous.map(|_| Unit {
            start: at - 3,
            end: at - 1,
            character: None,
            control: false,
        });
        if (0xd800..=0xdbff).contains(&word) {
            self.high = Some(word);
            [invalid, None]
        } else {
            [
                invalid,
                Some(Unit {
                    start: at - 1,
                    end: at + 1,
                    character: char::from_u32(u32::from(word)),
                    control: false,
                }),
            ]
        }
    }
}

#[cfg(test)]
#[path = "strings_tests.rs"]
mod tests;
