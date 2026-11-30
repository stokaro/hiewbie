//! Incremental, byte-addressed string collection over one logical document generation.

use crate::codepage::{LegacyCodePage, cp437, cp866, pc_glyph};
use crate::formats::{Endian, FileRange};
use crate::translation::TranslationTable;
use crate::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};
use std::{collections::VecDeque, fmt, sync::Arc};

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

#[derive(Debug)]
pub struct StringHit {
    pub range: FileRange,
    pub characters: u64,
    pub preview: String,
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

#[derive(Clone, Debug)]
struct PageStart {
    next: u64,
    run: Run,
    pending: Pending,
}

#[derive(Debug)]
pub struct StringScan {
    range: FileRange,
    generation: u64,
    end: u64,
    next: u64,
    encoding: StringEncoding,
    policy: StringPolicy,
    minimum: u64,
    filter: Vec<char>,
    run: Run,
    pending: Pending,
    hits: Vec<StringHit>,
    page: u64,
    history: VecDeque<PageStart>,
    page_start: PageStart,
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
        let next = match request.encoding {
            StringEncoding::AlignedUtf16 { odd, .. } if (first & 1 == 1) != odd && first < end => {
                first + 1
            }
            _ => first,
        };
        Ok(Self {
            range,
            generation,
            end,
            next,
            encoding: request.encoding.clone(),
            policy: request.policy,
            minimum: request.minimum,
            filter: request.filter.chars().collect(),
            run: Run::default(),
            pending: Pending::default(),
            hits: Vec::new(),
            page: 1,
            history: VecDeque::new(),
            page_start: PageStart {
                next,
                run: Run::default(),
                pending: Pending::default(),
            },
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
    pub const fn scanned(&self) -> u64 {
        self.next - self.range.offset.get()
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
        self.page_start = PageStart {
            next: self.next,
            run: self.run.clone(),
            pending: self.pending,
        };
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
        self.next = self.page_start.next;
        self.run = self.page_start.run.clone();
        self.pending = self.page_start.pending;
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
        let len = (self.end - self.next).min(budget.min(MAX_READ_BYTES) as u64) as usize;
        let mut bytes = vec![0; len];
        if len != 0 {
            let read = document.read_at(FileOffset::new(self.next), &mut bytes)?;
            if read != len {
                return Err(Error::OutOfBounds {
                    offset: self.next,
                    length: len as u64,
                    document_len: document.len(),
                });
            }
        }

        for byte in bytes {
            let at = self.next;
            self.next += 1;
            for unit in self
                .pending
                .decode(&self.encoding, byte, at)
                .into_iter()
                .flatten()
            {
                self.collect(unit);
            }
            if self.hits.len() == PAGE_HITS {
                self.progress = if self.next == self.end && self.run.chars < self.minimum {
                    StringProgress::Complete
                } else {
                    StringProgress::More
                };
                return Ok(self.progress);
            }
        }
        if self.next == self.end {
            // Pending partial UTF code units are unclassified at EOF. The run
            // ends at the last complete printable scalar, before those bytes.
            self.finish_run();
            self.progress = StringProgress::Complete;
        }
        Ok(self.progress)
    }

    fn collect(&mut self, unit: Unit) {
        let Some(character) = unit.character else {
            self.finish_run();
            return;
        };
        if let StringEncoding::AlignedUtf16 {
            output_page: Some(page),
            ..
        } = self.encoding
        {
            let mut buffer = [0; 4];
            let projected = page
                .encode(character, &mut buffer)
                .iter()
                .copied()
                .map(pc_glyph);
            if !StringPolicy::Printable.accepts(character)
                || !projected.clone().all(|glyph| self.policy.accepts(glyph))
            {
                self.finish_run();
                return;
            }
            for glyph in projected {
                self.collect_character(unit, glyph);
            }
        } else if self.policy.accepts(character) {
            self.collect_character(unit, character);
        } else {
            self.finish_run();
        }
    }

    fn collect_character(&mut self, unit: Unit, c: char) {
        if self.run.chars == 0 {
            self.run.start = unit.start;
        }
        let limit = if self.filter.is_empty() {
            PREVIEW_CHARS
        } else {
            FILTER_WINDOW
        };
        if self.run.chars < limit as u64 {
            self.run.prefix.push(c);
        }
        self.run.chars += 1;
        self.run.end = unit.end;
    }

    fn finish_run(&mut self) {
        if self.run.chars >= self.minimum && matches_filter(&self.filter, &self.run.prefix) {
            let range = FileRange {
                offset: FileOffset::new(self.run.start),
                len: self.run.end - self.run.start,
            };
            let preview = self.run.prefix.chars().take(PREVIEW_CHARS).collect();
            self.hits.push(StringHit {
                range,
                characters: self.run.chars,
                preview,
            });
        }
        self.run.chars = 0;
        self.run.prefix.clear();
    }
}

fn matches_filter(pattern: &[char], prefix: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    let text: Vec<char> = prefix.chars().collect();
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
    next: u64,
    end: u64,
}

impl TextUtf8Decoder {
    pub fn new(encoding: StringEncoding, range: FileRange) -> Result<Self, Error> {
        let start = range.offset.get();
        let end = range.end().map_err(crate::analysis::analysis_error)?.get();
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
            next: start,
            end,
        })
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
                .decode(&self.encoding, byte, at)
                .into_iter()
                .flatten()
            {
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
                        push_utf8(output, pc_glyph(value));
                    }
                } else {
                    push_utf8(output, character);
                }
            }
        }
        Ok(())
    }

    pub fn finish(&self) -> Result<(), Error> {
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
}

#[derive(Clone, Copy, Debug, Default)]
struct Pending {
    utf8: [u8; 4],
    utf8_len: usize,
    first_byte: Option<u8>,
    high: Option<u16>,
}

impl Pending {
    fn decode(&mut self, encoding: &StringEncoding, byte: u8, at: u64) -> [Option<Unit>; 2] {
        let scalar = match encoding {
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
                }),
                None,
            ];
        }
        let invalid = previous.map(|_| Unit {
            start: at - 3,
            end: at - 1,
            character: None,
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
                }),
            ]
        }
    }
}

#[cfg(test)]
#[path = "strings_tests.rs"]
mod tests;
