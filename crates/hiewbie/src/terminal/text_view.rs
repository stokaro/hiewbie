use std::cell::RefCell;
use std::collections::VecDeque;
use std::ops::{ControlFlow, Range};

use hiewbie_core::codepage::LegacyCodePage;
use hiewbie_core::encoding::{self, DecodeStatus};
use hiewbie_core::formats::{Endian, FileRange};
use hiewbie_core::{
    ByteSource, Command, Document, DocumentRevision, Editor, Error, FileOffset, MAX_READ_BYTES,
    RowKey, ViewMode,
};
use ratatui::Frame;
use ratatui::buffer::CellWidth;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Margin, Rect};
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use unicode_segmentation::UnicodeSegmentation;

use super::hex_view::{BYTE_BODY, pc_glyph};
use super::modal_keys::{self, Binding};
use super::mouse::PercentBarAction;
use super::render::{FOCUSED_ROW, HEADER, MARK, SEARCH_HIT, dialog_surface};
use super::text_encoding::{DetectedEncoding, TextDecoder, TextEncoding, Utf16Decoder};
use super::text_native::NativeViewDecoder;
use super::{Dialog, Ui, UiAction, unsafe_terminal_character};
use crate::settings::{PositionBar, TabSize};
use crate::startup::InitialPosition;

const LINE_COLUMNS: usize = 512;
const COLUMN_SHIFT: usize = 20;
const BACKWARD_TAB_COLUMNS: usize = 5;
const ROW_BYTES: usize = LINE_COLUMNS + 2;
const UNICODE_ROW_BYTES: usize = LINE_COLUMNS * 4 + 4;
const TEXT_SAMPLE_BYTES: usize = encoding::AUTO_SAMPLE_BYTES;
const LAYOUT_SAMPLE_BYTES: usize = 1024;
const ROW_LOOKAHEAD: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineFeed {
    Auto,
    CrLf,
    Cr,
    Lf,
    Null,
}

#[derive(Clone, Copy)]
pub(super) enum LineFeedAction {
    Select(LineFeed),
    Next,
}

pub(super) const LINE_FEED_KEYS: &[Binding<LineFeedAction>] = &[
    Binding::new(
        1,
        LineFeed::LABELS[0],
        LineFeedAction::Select(LineFeed::CrLf),
    ),
    Binding::new(2, LineFeed::LABELS[1], LineFeedAction::Select(LineFeed::Cr)),
    Binding::new(3, LineFeed::LABELS[2], LineFeedAction::Select(LineFeed::Lf)),
    Binding::new(
        4,
        LineFeed::LABELS[3],
        LineFeedAction::Select(LineFeed::Null),
    ),
    Binding::new(6, "Next", LineFeedAction::Next),
];

impl LineFeed {
    const ALL: [Self; 4] = [Self::CrLf, Self::Cr, Self::Lf, Self::Null];
    pub(super) const LABELS: [&str; 4] = ["CR/LF", "CR", "LF", "NULL"];

    fn units(self, first: Option<u16>, second: Option<u16>) -> usize {
        match (self, first, second) {
            (Self::Auto | Self::CrLf, Some(13), Some(10)) => 2,
            (Self::Auto, Some(13 | 10), _) => 1,
            (Self::Cr, Some(13), _) | (Self::Lf, Some(10), _) | (Self::Null, Some(0), _) => 1,
            _ => 0,
        }
    }

    pub(super) fn index(self) -> usize {
        Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy)]
struct TextOptions {
    line_feed: LineFeed,
    line_feed_override: Option<LineFeed>,
    wrap: bool,
    tabs: bool,
    detected: DetectedEncoding,
}

/// Complete [`Command::MoveTextRows`] without a window: the rows of a window
/// of 80 columns with the default settings.
pub(crate) fn move_text_rows<S: ByteSource>(
    editor: &mut Editor<S>,
    rows: i64,
) -> Result<(), Error> {
    let text = TextView::default();
    let origin = editor.cursor().get();
    let document = editor.document_mut();
    let automatic = text.encoding.uses_automatic_detection();
    let options = TextOptions::sample(document, automatic)?;
    let next = text.layout(options).move_rows(document, origin, rows)?;
    editor.place_text_row(FileOffset::new(next));
    Ok(())
}

/// The start of the line that Text selects for a byte of another view, for
/// the same window as [`move_text_rows`].
pub(crate) fn text_row_start<S: ByteSource>(
    editor: &mut Editor<S>,
    at: FileOffset,
) -> Result<FileOffset, Error> {
    let text = TextView::default();
    let document = editor.document_mut();
    let automatic = text.encoding.uses_automatic_detection();
    let options = TextOptions::sample(document, automatic)?;
    text.layout(options)
        .goto_context(document, at.get(), None)
        .map(FileOffset::new)
}

impl TextOptions {
    fn sample<S: ByteSource>(document: &mut Document<S>, automatic: bool) -> Result<Self, Error> {
        let mut sample = [0; TEXT_SAMPLE_BYTES + ROW_LOOKAHEAD];
        let count = document.read_at(FileOffset::new(0), &mut sample)?;
        Ok(Self::detect(
            &sample[..count],
            (count as u64) < document.len(),
            automatic,
        ))
    }

    fn detect(bytes: &[u8], sample_cut: bool, automatic: bool) -> Self {
        let sample = &bytes[..bytes.len().min(TEXT_SAMPLE_BYTES)];
        let sample_cut = sample_cut || sample.len() < bytes.len();
        let detection = if automatic {
            encoding::detect_auto(sample, !sample_cut)
        } else {
            // Explicit BOM-aware profiles still need the Unicode marker. Only
            // Auto is allowed to propose a statistical legacy encoding.
            encoding::detect(sample, !sample_cut)
        };
        let bom = detection.evidence == encoding::DetectionEvidence::Bom;
        let unicode = match detection.encoding {
            Some(encoding::EncodingId::UTF16LE) => Some(if bom {
                DetectedEncoding::Utf16(Endian::Little)
            } else {
                DetectedEncoding::Utf16Heuristic(Endian::Little)
            }),
            Some(encoding::EncodingId::UTF16BE) => Some(if bom {
                DetectedEncoding::Utf16(Endian::Big)
            } else {
                DetectedEncoding::Utf16Heuristic(Endian::Big)
            }),
            Some(encoding::EncodingId::UTF32LE) => Some(if bom {
                DetectedEncoding::Utf32(Endian::Little)
            } else {
                DetectedEncoding::Utf32Heuristic(Endian::Little)
            }),
            Some(encoding::EncodingId::UTF32BE) => Some(if bom {
                DetectedEncoding::Utf32(Endian::Big)
            } else {
                DetectedEncoding::Utf32Heuristic(Endian::Big)
            }),
            _ => None,
        };
        if let Some(detected) = unicode {
            return Self {
                line_feed: LineFeed::Auto,
                line_feed_override: None,
                wrap: false,
                tabs: true,
                detected,
            };
        }
        let utf8_text = match std::str::from_utf8(sample) {
            Ok(text) => Some(text),
            Err(error) if sample_cut && error.error_len().is_none() => {
                std::str::from_utf8(&sample[..error.valid_up_to()]).ok()
            }
            Err(_) => None,
        }
        .is_some_and(|text| {
            text.chars()
                .all(|character| matches!(character, '\t' | '\r' | '\n') || !character.is_control())
        });
        let layout_sample = &sample[..sample.len().min(LAYOUT_SAMPLE_BYTES)];
        let pc_text = layout_sample
            .iter()
            .all(|byte| matches!(byte, b'\t' | b'\r' | b'\n' | 0x20..=0x7e | 0x80..=0xff));
        let printable_text = utf8_text || pc_text;
        let line_feed = if printable_text {
            match sample.iter().position(|byte| matches!(byte, b'\r' | b'\n')) {
                Some(index) if bytes[index..].starts_with(b"\r\n") => LineFeed::CrLf,
                Some(index) if bytes[index] == b'\n' => LineFeed::Lf,
                Some(_) => LineFeed::Cr,
                None => LineFeed::Auto,
            }
        } else {
            LineFeed::CrLf
        };
        Self {
            line_feed,
            line_feed_override: None,
            wrap: bytes.is_empty() || !printable_text,
            tabs: printable_text,
            detected: match detection.encoding {
                Some(encoding::EncodingId::UTF8) => DetectedEncoding::Utf8,
                Some(id) => DetectedEncoding::Native(id),
                None if bytes.is_empty() => DetectedEncoding::Utf8,
                None => DetectedEncoding::Cp437,
            },
        }
    }

    fn line_feed_for(self, decoder: TextDecoder<'_>) -> LineFeed {
        self.line_feed_override.unwrap_or(
            if matches!(decoder, TextDecoder::Utf16(_) | TextDecoder::Native(_)) {
                LineFeed::Auto
            } else {
                self.line_feed
            },
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TextViewport {
    horizontal: usize,
    line_feed_override: Option<LineFeed>,
    wrap: bool,
    tabs: bool,
}

pub(super) struct TextView {
    pub(super) encoding: TextEncoding,
    options: Option<TextOptions>,
    detection_revision: Option<(DocumentRevision, bool)>,
    profile: crate::settings::Text,
    columns: usize,
    horizontal: usize,
    placed: Option<(u64, u64)>,
    pub(super) end_search_anchor: Option<FileOffset>,
    pub(super) rendered: std::ops::Range<u64>,
    native: RefCell<NativeViewDecoder>,
    index: Option<TextIndex>,
}

struct TextIndex {
    encoding: encoding::EncodingId,
    target: FileOffset,
    indexed_until: u64,
    revision: DocumentRevision,
    goto: Option<FileOffset>,
}

impl Default for TextView {
    fn default() -> Self {
        Self {
            encoding: TextEncoding::default(),
            options: None,
            detection_revision: None,
            profile: Default::default(),
            columns: 79,
            horizontal: 0,
            placed: None,
            end_search_anchor: None,
            rendered: 0..0,
            native: RefCell::default(),
            index: None,
        }
    }
}

impl TextView {
    pub(super) fn set_profile(&mut self, profile: crate::settings::Text) {
        self.profile = profile;
        self.encoding.set_profile(profile.encoding);
        self.encoding.set_xlt_code_page(profile.xlt_code_page);
        self.options = None;
        self.detection_revision = None;
    }

    fn layout(&self, options: TextOptions) -> TextLayout<'_> {
        let decoder = self.encoding.decoder(options.detected);
        TextLayout {
            tab_size: self.profile.tab_size,
            options,
            decoder,
            native: &self.native,
            line_feed: options.line_feed_for(decoder),
            columns: if options.wrap {
                self.columns
            } else {
                LINE_COLUMNS
            },
        }
    }

    pub(super) fn detected_encoding(&self) -> DetectedEncoding {
        self.options
            .map_or(DetectedEncoding::default(), |options| options.detected)
    }

    pub(super) fn viewport(&self) -> Option<TextViewport> {
        let options = self.options?;
        Some(TextViewport {
            horizontal: self.horizontal,
            line_feed_override: options.line_feed_override,
            wrap: options.wrap,
            tabs: options.tabs,
        })
    }

    pub(super) fn top(&self, cursor: u64) -> u64 {
        match self.placed {
            Some((at, top)) if at == cursor => top,
            _ => cursor,
        }
    }

    pub(super) fn place(&mut self, cursor: u64, top: u64) {
        self.placed = Some((cursor, top));
    }

    /// The columns of the pane that show text.
    pub(super) fn columns(&self) -> usize {
        self.columns
    }

    fn last_column(&self) -> usize {
        LINE_COLUMNS.saturating_sub(self.columns)
    }

    pub(super) fn restore_horizontal(&mut self, column: u16) {
        self.horizontal = usize::from(column).min(self.last_column());
    }

    pub(super) fn horizontal(&self) -> Option<usize> {
        self.options
            .filter(|options| !options.wrap)
            .map(|_| self.horizontal)
    }
}

enum Unit<'a> {
    Byte(u8),
    Unicode(&'a str, usize),
    Native(&'a str, usize),
    Invisible(usize),
    Converted(char, LegacyCodePage, usize),
}

enum Glyph<'a> {
    Tab,
    Single(char),
    Unicode(&'a str),
    Converted([char; 4], usize),
}

fn grapheme_units(
    text: &str,
    encoded_len: impl Fn(&str) -> usize,
) -> impl Iterator<Item = Unit<'_>> {
    text.graphemes(true).flat_map(move |grapheme| {
        let unit = |text| Some(Unit::Unicode(text, encoded_len(text)));
        // The explicit CR and LF modes must see both members of a CRLF pair.
        if grapheme == "\r\n" {
            [unit("\r"), unit("\n")]
        } else {
            [unit(grapheme), None]
        }
        .into_iter()
        .flatten()
    })
}

enum Utf16Run {
    Text(Range<usize>),
    Raw(Range<usize>),
}

fn utf16_scalar(decoder: Utf16Decoder, bytes: &[u8], word: u16) -> Option<(char, usize)> {
    if let Some(character) = char::from_u32(u32::from(word)) {
        return Some((character, 2));
    }
    if !(0xd800..=0xdbff).contains(&word) {
        return None;
    }
    let low = decoder.word(bytes.get(2..)?)?;
    char::decode_utf16([word, low])
        .next()?
        .ok()
        .map(|character| (character, 4))
}

fn text_scalar_width(decoder: TextDecoder<'_>, offset: u64, bytes: &[u8]) -> Option<usize> {
    match decoder {
        TextDecoder::Utf8 => {
            let width = match bytes.first()? {
                0..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return None,
            };
            std::str::from_utf8(bytes.get(..width)?).ok().map(|_| width)
        }
        TextDecoder::Native(id) => encoding::decode_first(id, bytes, offset)
            .filter(|unit| matches!(unit.status, DecodeStatus::Valid | DecodeStatus::Bom))
            .map(|unit| (unit.source.end - unit.source.start) as usize),
        TextDecoder::Utf16(decoder) => {
            if !decoder.aligned(offset) {
                return None;
            }
            utf16_scalar(decoder, bytes, decoder.word(bytes)?).map(|(_, width)| width)
        }
        _ => bytes.first().map(|_| 1),
    }
}

fn utf16_runs(
    decoder: Utf16Decoder,
    bytes: &[u8],
    offset: u64,
    line_feed: LineFeed,
) -> (String, Vec<Utf16Run>) {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let source = &bytes[index..];
        let word = if decoder.aligned(offset + index as u64) {
            decoder.word(source)
        } else {
            None
        };
        if let Some((character, length)) = word.and_then(|word| utf16_scalar(decoder, source, word))
        {
            let start = text.len();
            text.push(character);
            if let Some(Utf16Run::Text(run)) = runs.last_mut() {
                run.end = text.len();
            } else {
                runs.push(Utf16Run::Text(start..text.len()));
            }
            index += length;
            if matches!(word, Some(0 | 10 | 13))
                && line_feed.units(word, source.get(2..).and_then(|rest| decoder.word(rest))) != 0
            {
                break;
            }
        } else {
            // Keep each byte of malformed or misaligned input individually addressable.
            let end = index + if word.is_some() { 2 } else { 1 };
            if let Some(Utf16Run::Raw(run)) = runs.last_mut() {
                run.end = end;
            } else {
                runs.push(Utf16Run::Raw(index..end));
            }
            index = end;
        }
    }
    (text, runs)
}

fn converted_units(
    decoder: Utf16Decoder,
    page: LegacyCodePage,
    bytes: &[u8],
    offset: u64,
) -> impl Iterator<Item = Unit<'_>> {
    let mut index = 0;
    std::iter::from_fn(move || {
        let remaining = &bytes[index..];
        let first = *remaining.first()?;
        if decoder.aligned(offset + index as u64)
            && let Some((character, width)) = decoder
                .word(remaining)
                .and_then(|word| utf16_scalar(decoder, remaining, word))
        {
            index += width;
            return Some(Unit::Converted(character, page, width));
        }
        index += 1;
        Some(Unit::Byte(first))
    })
}

impl<'a> Unit<'a> {
    fn can_end_line(&self) -> bool {
        matches!(
            self,
            Self::Byte(0 | b'\r' | b'\n')
                | Self::Unicode("\0" | "\r" | "\n", _)
                | Self::Native("\0" | "\r" | "\n", _)
                | Self::Converted('\0' | '\r' | '\n', _, _)
        )
    }

    fn len(&self) -> usize {
        match self {
            Self::Byte(_) => 1,
            Self::Unicode(_, bytes)
            | Self::Native(_, bytes)
            | Self::Invisible(bytes)
            | Self::Converted(_, _, bytes) => *bytes,
        }
    }

    fn glyph(self, decoder: TextDecoder<'_>) -> Glyph<'a> {
        match self {
            Self::Byte(byte) => Glyph::Single(decoder.glyph(byte)),
            Self::Converted(character, page, _) => {
                let mut bytes = [0; 4];
                let encoded = page.encode(character, &mut bytes);
                let mut chars = [' '; 4];
                for (character, &byte) in chars.iter_mut().zip(encoded) {
                    *character = page.glyph(byte);
                }
                Glyph::Converted(chars, encoded.len())
            }
            Self::Invisible(_) => Glyph::Single('�'),
            Self::Unicode(text, _) | Self::Native(text, _) => match text.as_bytes() {
                [ascii] => Glyph::Single(pc_glyph(*ascii)),
                _ if text.contains(unsafe_terminal_character) || text.cell_width() == 0 => {
                    Glyph::Single('�')
                }
                _ => Glyph::Unicode(text),
            },
        }
    }
}

impl Glyph<'_> {
    fn columns(&self, column: usize, tab_size: TabSize) -> usize {
        match self {
            Self::Tab => tab_size.columns() - column % tab_size.columns(),
            Self::Single(_) => 1,
            Self::Unicode(text) => usize::from(text.cell_width()),
            Self::Converted(_, width) => *width,
        }
    }
}

struct TextLayout<'a> {
    tab_size: TabSize,
    options: TextOptions,
    line_feed: LineFeed,
    columns: usize,
    decoder: TextDecoder<'a>,
    native: &'a RefCell<NativeViewDecoder>,
}

struct TextRow {
    content_bytes: usize,
    delimiter_bytes: usize,
}

impl TextRow {
    fn bytes(&self) -> usize {
        self.content_bytes + self.delimiter_bytes
    }
}

struct TextReadWindow {
    bytes: Vec<u8>,
    start: u64,
    limit: usize,
    row_read: usize,
}

impl TextReadWindow {
    fn new(rows: usize, row_bytes: usize) -> Self {
        let row_read = row_bytes + ROW_LOOKAHEAD;
        Self {
            bytes: Vec::new(),
            start: 0,
            limit: (rows * row_read).min(MAX_READ_BYTES),
            row_read,
        }
    }

    fn row<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        offset: u64,
    ) -> Result<&[u8], Error> {
        let available = document.len().saturating_sub(offset);
        if available == 0 {
            return Ok(&[]);
        }
        let index = offset - self.start;
        let needed = available.min(self.row_read as u64);
        if index + needed <= self.bytes.len() as u64 {
            return Ok(&self.bytes[index as usize..]);
        }

        // Start the next read at the next complete row. Keep enough lookahead
        // to recognize a CRLF or UTF-8 sequence at the end of the window.
        self.start = offset;
        self.bytes
            .resize(available.min(self.limit as u64) as usize, 0);
        let count = document.read_at(FileOffset::new(offset), &mut self.bytes)?;
        self.bytes.truncate(count);
        Ok(&self.bytes)
    }
}

impl TextLayout<'_> {
    fn prepare_native<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        offset: u64,
    ) -> Result<(), Error> {
        if let TextDecoder::Native(id) = self.decoder {
            self.native.borrow_mut().prepare(document, id, offset)?;
        }
        Ok(())
    }

    fn row_bytes(&self) -> usize {
        if self.decoder.is_unicode() {
            UNICODE_ROW_BYTES
        } else {
            ROW_BYTES
        }
    }

    fn line_ending(&self, bytes: &[u8], offset: u64) -> usize {
        if let TextDecoder::Native(id) = self.decoder {
            let Some(first) = self.native.borrow().first(id, bytes, offset) else {
                return 0;
            };
            if first.status != DecodeStatus::Valid {
                return 0;
            }
            let width = (first.source.end - first.source.start) as usize;
            let scalar = |text: &str| match text {
                "\r" => Some(13),
                "\n" => Some(10),
                "\0" => Some(0),
                _ => None,
            };
            let first_value = scalar(&first.text);
            let second = bytes
                .get(width..)
                .and_then(|bytes| self.native.borrow().first(id, bytes, offset + width as u64));
            let units = self.line_feed.units(
                first_value,
                second.as_ref().and_then(|unit| scalar(&unit.text)),
            );
            return match units {
                1 => width,
                2 => {
                    width + second.map_or(0, |unit| (unit.source.end - unit.source.start) as usize)
                }
                _ => 0,
            };
        }
        if let TextDecoder::Utf16(decoder) = self.decoder {
            if !decoder.aligned(offset) {
                return 0;
            }
            return 2 * self.line_feed.units(
                decoder.word(bytes),
                bytes.get(2..).and_then(|rest| decoder.word(rest)),
            );
        }
        self.line_feed.units(
            bytes.first().copied().map(u16::from),
            bytes.get(1).copied().map(u16::from),
        )
    }

    fn visit_units<B>(
        &self,
        bytes: &[u8],
        offset: u64,
        mut visit: impl for<'a> FnMut(Unit<'a>) -> ControlFlow<B>,
    ) -> ControlFlow<B> {
        if let TextDecoder::Native(id) = self.decoder {
            let units = match self.native.borrow_mut().decode(id, bytes, offset) {
                Ok(units) => units,
                Err(_) => return bytes.iter().copied().map(Unit::Byte).try_for_each(visit),
            };
            let mut first = 0;
            while first < units.len() {
                let unit = &units[first];
                let width = (unit.source.end - unit.source.start) as usize;
                if unit.status == DecodeStatus::Bom
                    || (unit.status == DecodeStatus::Control && unit.text.is_empty())
                {
                    visit(Unit::Invisible(width))?;
                    first += 1;
                } else if unit.status == DecodeStatus::Valid {
                    // Group neighboring scalars before measuring terminal cells. Every
                    // boundary retains its source span, including variable-width text.
                    let mut text = String::new();
                    let mut boundaries = Vec::new();
                    let mut source_len = 0;
                    let mut end = first;
                    while end < units.len() && units[end].status == DecodeStatus::Valid {
                        text.push_str(&units[end].text);
                        source_len += (units[end].source.end - units[end].source.start) as usize;
                        boundaries.push((text.len(), source_len));
                        end += 1;
                    }
                    let mut text_start = 0;
                    let mut source_start = 0;
                    let mut text_end = 0;
                    let mut boundary_index = 0;
                    for grapheme in text.graphemes(true) {
                        // CR and LF must remain separate for explicit newline modes.
                        let parts: &[&str] = if grapheme == "\r\n" {
                            &["\r", "\n"]
                        } else {
                            &[grapheme]
                        };
                        for part in parts {
                            text_end += part.len();
                            while boundaries
                                .get(boundary_index)
                                .is_some_and(|&(end, _)| end < text_end)
                            {
                                boundary_index += 1;
                            }
                            if let Some(&(_, source_end)) = boundaries
                                .get(boundary_index)
                                .filter(|&&(end, _)| end == text_end)
                            {
                                visit(Unit::Native(
                                    &text[text_start..text_end],
                                    source_end - source_start,
                                ))?;
                                text_start = text_end;
                                source_start = source_end;
                            }
                        }
                    }
                    first = end;
                } else {
                    let start = (unit.source.start - offset) as usize;
                    let end = (unit.source.end - offset) as usize;
                    for &byte in &bytes[start..end] {
                        visit(Unit::Byte(byte))?;
                    }
                    first += 1;
                }
            }
            ControlFlow::Continue(())
        } else if let TextDecoder::Utf16(decoder) = self.decoder {
            if let Some(page) = decoder.page {
                return converted_units(decoder, page, bytes, offset).try_for_each(visit);
            }
            let (text, runs) = utf16_runs(decoder, bytes, offset, self.line_feed);
            runs.into_iter()
                .flat_map(|run| {
                    let (text, raw) = match run {
                        Utf16Run::Text(range) => (&text[range], &[][..]),
                        Utf16Run::Raw(range) => ("", &bytes[range]),
                    };
                    grapheme_units(text, |grapheme| 2 * grapheme.encode_utf16().count())
                        .chain(raw.iter().copied().map(Unit::Byte))
                })
                .try_for_each(visit)
        } else if matches!(self.decoder, TextDecoder::Utf8) && !bytes.is_ascii() {
            bytes
                .utf8_chunks()
                .flat_map(|chunk| {
                    grapheme_units(chunk.valid(), str::len)
                        .chain(chunk.invalid().iter().copied().map(Unit::Byte))
                })
                .try_for_each(visit)
        } else {
            bytes.iter().copied().map(Unit::Byte).try_for_each(visit)
        }
    }

    fn visible_glyph<'a>(&self, unit: Unit<'a>) -> Option<Glyph<'a>> {
        if matches!(unit, Unit::Unicode("\u{feff}", _) | Unit::Invisible(_)) {
            return None;
        }
        let tab = match unit {
            Unit::Unicode("\t", _) | Unit::Native("\t", _) | Unit::Converted('\t', _, _) => true,
            Unit::Byte(b'\t') => {
                !matches!(self.decoder, TextDecoder::Utf16(_) | TextDecoder::Native(_))
            }
            _ => false,
        };
        Some(if tab && self.options.tabs {
            Glyph::Tab
        } else {
            unit.glyph(self.decoder)
        })
    }

    fn consume(
        &self,
        bytes: &[u8],
        offset: u64,
        mut emit: impl for<'a> FnMut(Range<usize>, Range<usize>, Glyph<'a>),
    ) -> TextRow {
        let limit = self.row_bytes().min(bytes.len());
        let bytes = &bytes[..bytes.len().min(limit + ROW_LOOKAHEAD)];
        let mut index = 0;
        let mut column = 0;
        let result = self.visit_units(bytes, offset, |unit| {
            if index >= limit {
                return ControlFlow::Break(0);
            }
            let ending = if unit.can_end_line() {
                self.line_ending(&bytes[index..], offset + index as u64)
            } else {
                0
            };
            if ending != 0 || column == self.columns {
                return ControlFlow::Break(ending);
            }
            let end = index + unit.len();
            let Some(glyph) = self.visible_glyph(unit) else {
                index = end;
                return ControlFlow::Continue(());
            };
            let next = column + glyph.columns(column, self.tab_size);
            if next > self.columns
                && matches!(glyph, Glyph::Unicode(_) | Glyph::Converted(_, _))
                && column != 0
            {
                return ControlFlow::Break(0);
            }
            let next = next.min(self.columns);
            emit(index..end, column..next, glyph);
            index = end;
            column = next;
            ControlFlow::Continue(())
        });
        let delimiter_bytes = match result {
            ControlFlow::Break(bytes) => bytes,
            ControlFlow::Continue(()) => 0,
        };
        TextRow {
            content_bytes: index,
            delimiter_bytes,
        }
    }

    fn next(&self, bytes: &[u8], offset: u64) -> usize {
        self.consume(bytes, offset, |_, _, _| {}).bytes()
    }

    fn goto_context<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        target: u64,
        preceding_rows: Option<usize>,
    ) -> Result<u64, Error> {
        if target == 0 {
            return Ok(target);
        }
        let context_bytes = if preceding_rows.is_none() {
            if self.options.wrap {
                self.columns
            } else {
                LINE_COLUMNS
            }
        } else {
            self.row_bytes()
        };
        let lookback = target.min(context_bytes as u64) as usize;
        let start = target - lookback as u64;
        let mut sample = vec![0; lookback + ROW_LOOKAHEAD];
        self.prepare_native(document, start)?;
        let size = document.read_at(FileOffset::new(start), &mut sample)?;
        let sample = &sample[..size];
        if let TextDecoder::Native(id) = self.decoder {
            let _ = self.native.borrow_mut().decode(id, sample, start);
        }
        // Complete a delimiter when the target is on one of its bytes.
        let target = (lookback.saturating_sub(ROW_LOOKAHEAD - 1)..=lookback)
            .find_map(|index| {
                let ending = self.line_ending(sample.get(index..)?, start + index as u64);
                let end = index + ending;
                (ending != 0 && end > lookback).then_some(end)
            })
            .unwrap_or(lookback);
        // A target inside the first display row needs one more backward step
        // to keep the same amount of context as a target at the row's start.
        let line = (0..target).rev().find_map(|index| {
            let ending = self.line_ending(sample.get(index..target)?, start + index as u64);
            (ending != 0).then_some(index + ending)
        });
        let line = line.or_else(|| (start == 0).then_some(0));
        let rows = preceding_rows.unwrap_or(0);
        if rows == 0 {
            return Ok(start + line.unwrap_or(target) as u64);
        }
        let inside_first_row = line.filter(|&line| line < target).is_some_and(|line| {
            let Some(prefix) = sample.get(line..target) else {
                return false;
            };
            let narrow = match self.decoder {
                TextDecoder::Utf16(_) | TextDecoder::Native(_) => false,
                TextDecoder::Utf8 => prefix.is_ascii(),
                _ => true,
            };
            if narrow && !self.custom_stops() {
                let tabs = prefix
                    .iter()
                    .filter(|&&byte| self.options.tabs && byte == b'\t')
                    .count();
                prefix.len() + tabs * (BACKWARD_TAB_COLUMNS - 1) < self.columns
            } else {
                prefix.len()
                    < self
                        .consume(&sample[line..], start + line as u64, |_, _, _| {})
                        .content_bytes
            }
        });
        self.move_backward(
            document,
            start + target as u64,
            rows + usize::from(inside_first_row),
        )
    }

    fn move_rows<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        origin: u64,
        rows: i64,
    ) -> Result<u64, Error> {
        let count = usize::try_from(rows.unsigned_abs()).unwrap_or(usize::MAX);
        if rows < 0 {
            self.move_backward(document, origin, count)
        } else {
            self.move_forward(document, origin, count)
        }
    }

    fn move_forward<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        origin: u64,
        count: usize,
    ) -> Result<u64, Error> {
        let mut offset = origin;
        let mut window = TextReadWindow::new(count, self.row_bytes());
        let length = document.len();
        for _ in 0..count {
            self.prepare_native(document, offset)?;
            let next = offset + self.next(window.row(document, offset)?, offset) as u64;
            if next == offset || next >= length {
                return Ok(origin);
            }
            offset = next;
        }
        Ok(offset)
    }

    fn move_backward<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        mut offset: u64,
        mut count: usize,
    ) -> Result<u64, Error> {
        let row_read = self.row_bytes() + ROW_LOOKAHEAD;
        // Reserve one additional row for finding a preceding line boundary.
        let read_budget = if matches!(self.decoder, TextDecoder::Native(id) if NativeViewDecoder::needs_checkpoint(id))
        {
            8192
        } else {
            MAX_READ_BYTES
        };
        let rows_per_read = (read_budget - ROW_LOOKAHEAD) / row_read - 1;
        let mut data = Vec::new();
        while count > 0 && offset > 0 {
            let batch = count.min(rows_per_read);
            let distance = offset.min(((batch + 1) * row_read) as u64) as usize;
            let start = offset - distance as u64;
            data.resize(distance + ROW_LOOKAHEAD, 0);
            self.prepare_native(document, start)?;
            let size = document.read_at(FileOffset::new(start), &mut data)?;
            if let TextDecoder::Native(id) = self.decoder {
                let _ = self.native.borrow_mut().decode(id, &data[..size], start);
            }
            offset = start + self.previous(&data[..size], distance, batch, start) as u64;
            count -= batch;
        }
        Ok(offset)
    }

    fn custom_stops(&self) -> bool {
        self.options.tabs && !self.tab_size.is_default()
    }

    fn previous_narrow(&self, bytes: &[u8], mut at: usize, count: usize) -> Option<usize> {
        // With nonstandard stops, measure the actual rendered rows. Keep
        // HIEW's five-column reverse count only for the eight-column layout.
        if self.custom_stops()
            || matches!(self.decoder, TextDecoder::Utf16(_) | TextDecoder::Native(_))
        {
            return None;
        }
        let preceding_delimiter = |at: usize| {
            (at.saturating_sub(2)..at)
                .find(|&index| self.line_ending(&bytes[index..at], 0) == at - index)
        };
        for _ in 0..count {
            if at == 0 {
                break;
            }
            // Skip the preceding row's delimiter before measuring its content.
            // Check two bytes first so Auto treats CRLF as one delimiter.
            let end = preceding_delimiter(at).unwrap_or(at);
            let from = end.saturating_sub(self.columns);
            let tail = &bytes[from..end];
            if self.decoder.is_unicode() && !tail.is_ascii() {
                return None;
            }
            if self.options.tabs && tail.contains(&b'\t') {
                // HIEW's backward row scan counts five columns per tab.
                // Forward rendering still expands to the next tab stop.
                let mut columns = 0;
                for index in (from..end).rev() {
                    let ending = self.line_ending(&bytes[index..end], 0);
                    if ending != 0 {
                        at = index + ending;
                        break;
                    }
                    columns += if bytes[index] == b'\t' {
                        BACKWARD_TAB_COLUMNS
                    } else {
                        1
                    };
                    at = index;
                    if columns >= self.columns {
                        // When this tab crosses the margin, HIEW includes
                        // one more byte from the same physical line.
                        if columns > self.columns
                            && index > 0
                            && (!self.decoder.is_unicode() || bytes[index - 1].is_ascii())
                            && preceding_delimiter(index).is_none()
                        {
                            at -= 1;
                        }
                        break;
                    }
                }
                continue;
            }
            at = (from.saturating_sub(1)..end)
                .rev()
                .find_map(|index| {
                    let ending = self.line_ending(&bytes[index..end], 0);
                    (ending != 0).then_some(index + ending)
                })
                .map_or(from, |row| row.max(from));
        }
        Some(at)
    }

    fn previous(&self, bytes: &[u8], mut at: usize, mut count: usize, start: u64) -> usize {
        let unit_bytes = self.decoder.unit_alignment() as usize;
        // Raw navigation can place the viewport on either unit of a CRLF.
        // The first backward row step then completes that delimiter.
        let pair_bytes = 2 * unit_bytes;
        let pair = [Some(at), at.checked_sub(unit_bytes)]
            .into_iter()
            .flatten()
            .find(|&cr| self.line_ending(&bytes[cr..], start + cr as u64) == pair_bytes);
        if let Some(cr) = pair {
            at = cr + pair_bytes;
            count -= 1;
            if count == 0 {
                return at;
            }
        }
        if let Some(row) = self.previous_narrow(bytes, at, count) {
            return row;
        }
        // If the read starts in an unfinished physical line, skip to the first
        // known boundary. With no boundary in range, align from the current row.
        let first = if start == 0 {
            usize::from(matches!(self.decoder, TextDecoder::Utf16(decoder)
                if decoder.page.is_some() && !decoder.aligned(0)))
        } else if let Some(boundary) = (0..at).find_map(|index| {
            let ending = self.line_ending(&bytes[index..at], start + index as u64);
            (ending != 0 && index + ending < at).then_some(index + ending)
        }) {
            boundary
        } else if self.decoder.is_unicode() || self.custom_stops() {
            return self.previous_rendered_suffix(&bytes[..at], count, start);
        } else {
            at.saturating_sub(count * self.columns)
        };
        let mut starts = VecDeque::with_capacity(count);
        let mut row = first;
        while row < at {
            if starts.len() == count {
                starts.pop_front();
            }
            starts.push_back(row);
            row += self.next(&bytes[row..], start + row as u64);
        }
        starts.front().copied().unwrap_or(first)
    }

    fn previous_rendered_suffix(&self, bytes: &[u8], count: usize, offset: u64) -> usize {
        let end = bytes.len();
        let content_end = (end.saturating_sub(ROW_LOOKAHEAD)..end)
            .find(|&index| self.line_ending(&bytes[index..], offset + index as u64) == end - index)
            .unwrap_or(end);
        let bytes = &bytes[..content_end];
        let mut units = Vec::new();
        let mut index = 0;
        let _: ControlFlow<()> = self.visit_units(bytes, offset, |unit| {
            let start = index;
            index += unit.len();
            let width = match self.visible_glyph(unit) {
                Some(Glyph::Tab) => None,
                Some(glyph) => Some(glyph.columns(0, self.tab_size)),
                None => Some(0),
            };
            units.push((start, width));
            ControlFlow::Continue(())
        });
        let mut units = units.into_iter().rev().peekable();
        let mut at = bytes.len();
        for _ in 0..count {
            let end = at;
            let ends_with_tab = units.peek().is_some_and(|(_, width)| width.is_none());
            // The forward renderer clips a final tab to the remaining cells.
            // Its prefix must leave at least one cell for it to be consumed.
            let columns = self.columns - usize::from(ends_with_tab);
            let stop = self.tab_size.columns();
            let mut widths = [0; TabSize::MAX];
            let mut extended = [0; TabSize::MAX];
            if ends_with_tab && let Some((start, _)) = units.next() {
                at = start;
            }
            // Keep the suffix width for each incoming tab alignment.
            while let Some(&(start, width)) = units.peek() {
                for (column, total) in extended[..stop].iter_mut().enumerate() {
                    let width = width.unwrap_or(stop - column);
                    *total = width + widths[(column + width) % stop];
                }
                if at != end && (extended[0] > columns || end - start > self.row_bytes()) {
                    break;
                }
                at = start;
                std::mem::swap(&mut widths, &mut extended);
                units.next();
            }
        }
        at
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn text_navigation(&self) -> bool {
        self.editor.mode() == hiewbie_core::ViewMode::Text && !self.editor.is_editing()
    }

    /// The first column of the text: the one after a bar on the left.
    pub(super) fn text_left(&self) -> usize {
        usize::from(self.profile_layout.bar == PositionBar::Left)
    }

    pub(super) fn prepare_text(&mut self, area: Rect) {
        self.text.columns = usize::from(self.rows_width(area.width))
            .saturating_sub(self.text_left())
            .clamp(1, LINE_COLUMNS);
        self.text.horizontal = self.text.horizontal.min(self.text.last_column());
        self.visible_rows = usize::from(area.height.saturating_sub(2)).max(1);
        self.prepare_text_options();
    }

    pub(super) fn apply_text_startup(&mut self, position: &InitialPosition, area: Rect) {
        self.prepare_text(area);
        match position {
            InitialPosition::TextEnd => {
                self.text_end();
            }
            InitialPosition::TextOffset(_) => self.align_text_entry(self.editor.cursor()),
            _ => {}
        }
    }

    pub(super) fn align_text_entry(&mut self, entry: FileOffset) {
        self.text.end_search_anchor = None;
        let options = self.text_options();
        let layout = self.text.layout(options);
        let document = self.editor.document_mut();
        let result = layout.goto_context(document, entry.get(), None);
        self.text.placed = None;
        match result {
            Ok(origin) => {
                // The change of the view implies this movement, so it is no
                // step of a recording.
                self.editor.place_text_row(FileOffset::new(origin));
                self.mode_viewports.set_text_entry(entry);
            }
            Err(error) => self.notice_view_error(format!("Cannot read Text line: {error}")),
        }
    }

    pub(super) fn restore_text_viewport(&mut self, viewport: TextViewport) {
        let mut options = self.text_options();
        options.line_feed_override = viewport.line_feed_override;
        options.wrap = viewport.wrap;
        options.tabs = viewport.tabs;
        self.text.options = Some(options);
        self.text.horizontal = viewport.horizontal;
    }

    pub(super) fn prepare_text_options(&mut self) {
        self.text_options();
    }

    pub(super) fn enter_text_character(&mut self, character: char) -> UiAction {
        if unsafe_terminal_character(character) {
            self.notice("Use Tab and Hex input for control or formatting bytes");
            return UiAction::Continue;
        }
        let options = self.text_options();
        let decoder = self.text.encoding.decoder(options.detected);
        if matches!(decoder, TextDecoder::Native(id) if !id.supports_character_edit()) {
            self.notice("Ctrl+E opens the checked Text patch; Tab selects raw Hex input");
            return UiAction::Continue;
        }
        let Some(encoded) = decoder.encode(character) else {
            self.notice("Character is unavailable in the selected Text encoding");
            return UiAction::Continue;
        };
        let position = self.editor.cursor().get();
        let inserting = self.editor.is_inserting();
        if matches!(decoder, TextDecoder::Native(_))
            && !position.is_multiple_of(decoder.unit_alignment())
        {
            self.notice("Move to an encoded code-unit boundary or use Tab for raw Hex input");
            return UiAction::Continue;
        }
        if matches!(decoder, TextDecoder::Utf16(utf16) if !utf16.aligned(position)) {
            self.notice("Move to a UTF-16 word boundary or use Tab for raw Hex input");
            return UiAction::Continue;
        }

        if let TextDecoder::Native(id) = decoder {
            let replaced = match encoding::character_edit_span(
                self.editor.document_mut(),
                id,
                FileOffset::new(position),
                inserting,
            ) {
                Ok(replaced) => replaced,
                Err(Error::Unavailable(_)) => {
                    self.notice(
                        "Move to a valid source character boundary or use Tab for raw Hex input",
                    );
                    return UiAction::Continue;
                }
                Err(error) => {
                    self.notice(error.to_string());
                    return UiAction::Continue;
                }
            };
            self.hint("Character staged. F9 saves and Esc discards");
            return self.dispatch(Command::WriteCharacter { encoded, replaced });
        }

        let prefix = position.min(3) as usize;
        let start = position - prefix as u64;
        let mut window = [0; 7];
        let count = match self
            .editor
            .document_mut()
            .read_at(FileOffset::new(start), &mut window)
        {
            Ok(count) => count,
            Err(error) => {
                self.notice(format!("Cannot read the selected character: {error}"));
                return UiAction::Continue;
            }
        };
        let bytes = &window[..count];
        if decoder.is_unicode()
            && (0..prefix).any(|index| {
                text_scalar_width(decoder, start + index as u64, &bytes[index..])
                    .is_some_and(|width| index + width > prefix)
            })
        {
            self.notice("Move to the start of the character or use Tab for raw Hex input");
            return UiAction::Continue;
        }
        let replaced = if inserting {
            0
        } else if let Some(width) = text_scalar_width(decoder, position, &bytes[prefix..]) {
            width as u8
        } else {
            self.notice(if prefix == count {
                "End of file. Use Insert to append a character"
            } else {
                "Selected bytes are malformed. Use Tab for raw Hex input"
            });
            return UiAction::Continue;
        };
        self.hint("Character staged. F9 saves and Esc discards");
        self.dispatch(Command::WriteCharacter { encoded, replaced })
    }

    fn text_options(&mut self) -> TextOptions {
        let automatic = self.text.encoding.uses_automatic_detection();
        if let Some(mut options) = self.text.options {
            if self
                .text
                .detection_revision
                .as_ref()
                .is_some_and(|(revision, was_automatic)| {
                    *was_automatic == automatic
                        && (revision.matches(self.editor.document()) || self.editor.is_editing())
                })
            {
                return options;
            }
            options.detected = self
                .sample_text_options(automatic)
                .map_or(DetectedEncoding::default(), |detected| detected.detected);
            self.text.options = Some(options);
            return options;
        }
        let detected = self
            .sample_text_options(automatic)
            .unwrap_or_else(|| TextOptions::detect(&[], false, automatic));
        *self.text.options.get_or_insert_with(|| {
            let mut options = detected;
            let profile = self.text.profile;
            options.wrap = profile.wrap.unwrap_or(options.wrap);
            options.tabs = profile.tabs.unwrap_or(options.tabs);
            options.line_feed_override = match profile.newline {
                crate::settings::Newline::Auto => None,
                crate::settings::Newline::CrLf => Some(LineFeed::CrLf),
                crate::settings::Newline::Cr => Some(LineFeed::Cr),
                crate::settings::Newline::Lf => Some(LineFeed::Lf),
                crate::settings::Newline::Null => Some(LineFeed::Null),
            };
            options
        })
    }

    fn sample_text_options(&mut self, automatic: bool) -> Option<TextOptions> {
        let document = self.editor.document_mut();
        let revision = document.revision().ok()?;
        let options = TextOptions::sample(document, automatic).ok()?;
        self.text.detection_revision = Some((revision, automatic));
        Some(options)
    }

    pub(super) fn text_wrap_label(&self) -> &'static str {
        if self.text.horizontal().is_some() {
            "Wrap"
        } else {
            "Unwrap"
        }
    }

    /// HIEW 8.63 labels Ctrl+F6 with the state it switches to.
    pub(super) fn text_tabs_label(&self) -> &'static str {
        if self
            .text
            .options
            .as_ref()
            .is_none_or(|options| options.tabs)
        {
            "TabOff"
        } else {
            "TabOn"
        }
    }

    pub(super) fn toggle_text_tabs(&mut self) -> UiAction {
        let mut options = self.text_options();
        options.tabs = !options.tabs;
        self.text.options = Some(options);
        UiAction::Continue
    }

    pub(super) fn shift_text_view(&mut self, code: KeyCode) -> UiAction {
        let options = self.text_options();
        match code {
            KeyCode::PageUp => return self.dispatch(Command::MoveTextRows(-1)),
            KeyCode::PageDown => return self.dispatch(Command::MoveTextRows(1)),
            KeyCode::Left if options.wrap => return self.dispatch(Command::Move(1)),
            KeyCode::Right if options.wrap => return self.dispatch(Command::Move(-1)),
            KeyCode::Left => {
                self.mode_viewports.forget_text_entry();
                self.text.horizontal = self.text.horizontal.saturating_sub(COLUMN_SHIFT);
            }
            KeyCode::Right => {
                self.mode_viewports.forget_text_entry();
                self.text.horizontal =
                    (self.text.horizontal + COLUMN_SHIFT).min(self.text.last_column());
            }
            _ => {}
        }
        UiAction::Continue
    }

    pub(super) fn toggle_text_wrap(&mut self) -> UiAction {
        self.mode_viewports.forget_text_entry();
        let mut options = self.text_options();
        options.wrap = !options.wrap;
        self.text.horizontal = 0;
        self.text.options = Some(options);
        UiAction::Continue
    }

    pub(super) fn open_text_line_feed(&mut self) -> UiAction {
        let options = self.text_options();
        let decoder = self.text.encoding.decoder(options.detected);
        self.dialog = Some(Dialog::LineFeed(options.line_feed_for(decoder)));
        UiAction::Continue
    }

    pub(super) fn text_key(&mut self, code: KeyCode) -> Option<UiAction> {
        let options = self.text_options();
        let last_column = self.text.last_column();
        let column = &mut self.text.horizontal;
        if matches!(
            code,
            KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
        ) {
            self.mode_viewports.forget_text_entry();
        }
        match code {
            KeyCode::F(3) => {}
            KeyCode::Left if !options.wrap => *column = column.saturating_sub(1),
            KeyCode::Right if !options.wrap => *column = (*column + 1).min(last_column),
            KeyCode::Home if !options.wrap => *column = 0,
            KeyCode::End if !options.wrap => *column = last_column,
            KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End => {}
            _ => return None,
        }
        Some(UiAction::Continue)
    }

    pub(super) fn text_row_key(&mut self, key: RowKey) -> Result<(), Error> {
        let rows = match key {
            RowKey::Up => -1,
            RowKey::Down => 1,
            RowKey::PageUp => -(self.visible_rows as i64),
            RowKey::PageDown => self.visible_rows as i64,
            RowKey::FirstRow | RowKey::LastRow => {
                self.text_key(if key == RowKey::FirstRow {
                    KeyCode::Home
                } else {
                    KeyCode::End
                });
                return Ok(());
            }
        };
        self.dispatch_checked(Command::MoveTextRows(rows)).map(drop)
    }

    pub(super) fn text_line_feed_key(&mut self, mut selected: LineFeed, key: KeyEvent) {
        let index = selected.index();
        if key.modifiers.is_empty() {
            let choice = match key.code {
                KeyCode::Enter => Some(LineFeed::ALL[index]),
                KeyCode::Up => {
                    selected = LineFeed::ALL[index.saturating_sub(1)];
                    None
                }
                KeyCode::Down => {
                    selected = LineFeed::ALL[(index + 1).min(LineFeed::ALL.len() - 1)];
                    None
                }
                _ => modal_keys::action(LINE_FEED_KEYS, key)
                    .and_then(Result::ok)
                    .map(|action| match action {
                        LineFeedAction::Select(mode) => mode,
                        LineFeedAction::Next => LineFeed::ALL[(index + 1) % LineFeed::ALL.len()],
                    }),
            };
            if let Some(mode) = choice {
                let mut options = self.text_options();
                options.line_feed_override = Some(mode);
                self.text.options = Some(options);
                return;
            }
        }
        self.dialog = Some(Dialog::LineFeed(selected));
    }

    pub(super) fn text_end(&mut self) -> UiAction {
        let options = self.text_options();
        let layout = self.text.layout(options);
        let document = self.editor.document_mut();
        let eof = document.len();
        let offset = layout.move_backward(document, eof, self.visible_rows);
        let found = offset.is_ok();
        let action = self.apply_text_position(offset);
        if found {
            self.text.placed = None;
            self.text.end_search_anchor = Some(self.editor.cursor());
            self.editor.restart_search_at_boundary();
        }
        action
    }

    /// Complete [`Command::MoveTextRows`] with the rows of this window.
    pub(super) fn move_text_rows(&mut self, rows: i64) -> Result<(), Error> {
        let options = self.text_options();
        let layout = self.text.layout(options);
        let origin = self.text.top(self.editor.cursor().get());
        let next = layout.move_rows(self.editor.document_mut(), origin, rows)?;
        self.text.placed = None;
        self.editor.place_text_row(FileOffset::new(next));
        Ok(())
    }

    fn apply_text_position(&mut self, offset: Result<u64, Error>) -> UiAction {
        match offset {
            Ok(next) if next != 0 && next == self.editor.document().len() => {
                self.dispatch(Command::GotoTextEof)
            }
            Ok(next) => self.dispatch(Command::Goto(FileOffset::new(next))),
            Err(error) => {
                self.notice(format!("Read failed: {error}"));
                UiAction::Continue
            }
        }
    }

    pub(super) fn text_percentbar_target(
        &mut self,
        action: PercentBarAction,
    ) -> Result<FileOffset, Error> {
        use PercentBarAction::*;
        let options = self.text_options();
        let layout = self.text.layout(options);
        let origin = self.text.top(self.editor.cursor().get());
        let document = self.editor.document_mut();
        let rows = self.visible_rows;
        let target = match action {
            Start => 0,
            Byte(offset) => layout.goto_context(document, offset.get(), Some(rows / 2))?,
            PreviousPage => layout.move_backward(document, origin, rows)?,
            End | NextPage => {
                let last = layout.move_backward(document, document.len(), rows)?;
                if matches!(action, NextPage) {
                    layout.move_forward(document, origin, rows)?.min(last)
                } else {
                    last
                }
            }
        };
        if target != self.editor.cursor().get() {
            self.text.placed = None;
        }
        Ok(FileOffset::new(target))
    }

    pub(super) fn place_text_goto(&mut self, target: FileOffset) {
        self.text.end_search_anchor = None;
        self.mode_viewports.forget_text_entry();
        self.place_text_context(target, self.visible_rows / 2);
    }

    fn place_text_context(&mut self, target: FileOffset, rows: usize) {
        let options = self.text_options();
        let layout = self.text.layout(options);
        match layout.goto_context(self.editor.document_mut(), target.get(), Some(rows)) {
            Ok(top) if top != target.get() => {
                self.dispatch(Command::Goto(FileOffset::new(top)));
            }
            Ok(_) => {}
            Err(error) => {
                if !self.start_text_index(&error, Some(target)) {
                    self.notice_view_error(format!("Cannot read Goto context: {error}"));
                }
            }
        }
        self.text.placed = None;
    }

    fn start_text_index(&mut self, error: &Error, goto: Option<FileOffset>) -> bool {
        let Error::DecoderCheckpointRequired {
            encoding,
            offset: target,
        } = *error
        else {
            return false;
        };
        if !self.text_navigation() || self.dialog.is_some() || self.macro_replay.is_some() {
            return false;
        }
        let Ok(revision) = self.editor.document().revision() else {
            return false;
        };
        self.text.index = Some(TextIndex {
            encoding,
            target,
            indexed_until: 0,
            revision,
            goto,
        });
        true
    }

    pub(super) fn text_index_seek(&self) -> Option<(encoding::EncodingId, FileOffset)> {
        let index = self.text.index.as_ref()?;
        (self.text_navigation() && index.revision.matches(self.editor.document()))
            .then_some((index.encoding, index.target))
    }

    pub(super) fn report_text_index(&mut self, indexed_until: u64, ready: bool) {
        if let Some(index) = self.text.index.as_mut() {
            index.indexed_until = indexed_until;
        }
        if ready
            && let Some(index) = self.text.index.take()
            && let Some(target) = index.goto
        {
            self.place_text_context(target, self.visible_rows / 2);
        }
    }

    pub(super) fn leave_text_index(&mut self, message: impl AsRef<str>) {
        if self.text.index.take().is_none() {
            return;
        }
        let cursor = self.editor.cursor();
        self.dispatch(Command::SetMode(ViewMode::Hex));
        if self.editor.cursor() != cursor {
            self.dispatch(Command::Goto(cursor));
        }
        self.notice(message);
    }

    pub(super) fn render_text_index(&self, frame: &mut Frame<'_>, area: Rect) -> bool {
        let Some(index) = self.text.index.as_ref() else {
            return false;
        };
        let lines = vec![
            Line::raw("Indexing text; Esc shows raw bytes"),
            Line::raw(format!(
                "{:X} / {:X}",
                index.indexed_until,
                index.target.get()
            )),
        ];
        super::render::render_progress(frame, area, lines, true);
        true
    }

    pub(super) fn place_text_search_hit(&mut self, hit: FileOffset, center: bool) {
        self.mode_viewports.forget_text_entry();
        let cursor = hit.get();
        let top = if !center && self.text.rendered.contains(&cursor) {
            self.text.rendered.start
        } else {
            let options = self.text_options();
            let layout = self.text.layout(options);
            let document = self.editor.document_mut();
            let rows = self.visible_rows / 2 + 1;
            let top = layout
                .move_backward(document, cursor, rows)
                .unwrap_or(cursor);
            // Backward movement from inside a line counts that line's start.
            // From an exact line start it counts only preceding lines.
            if layout
                .move_forward(document, top, rows)
                .is_ok_and(|at| at == cursor)
            {
                layout.move_forward(document, top, 1).unwrap_or(top)
            } else {
                top
            }
        };
        self.text.place(cursor, top);
    }

    pub(super) fn render_text(&mut self, frame: &mut Frame<'_>, body: Rect) {
        self.mouse_map.begin(body);
        let cursor = self.editor.cursor().get();
        let length = self.editor.document().len();
        if self.reopen_required {
            frame.render_widget(
                Paragraph::new("<file was replaced; exit and reopen to verify its saved state>")
                    .style(BYTE_BODY),
                body,
            );
            return;
        }
        if self.text_index_seek().is_some() && self.render_text_index(frame, body) {
            return;
        }
        self.text.index = None;
        let top = self.text.top(cursor);
        // Keep the search placement only while the result owns the cursor.
        if self.text.placed.is_some_and(|(at, _)| at != cursor) {
            self.text.placed = None;
        }
        let options = self.text_options();
        let layout = self.text.layout(options);
        let scroll = self.text.horizontal().unwrap_or(0);
        let first = self.text_left();
        let right = scroll + usize::from(body.width).saturating_sub(first);
        let marked = self.editor.block_selection().map(|block| block.range);
        let search_match = self.view_search_match();
        let mut window = TextReadWindow::new(self.visible_rows, layout.row_bytes());
        let mut offset = top;
        if let Err(error) = layout.prepare_native(self.editor.document_mut(), top) {
            if self.start_text_index(&error, None) {
                self.render_text_index(frame, body);
            } else {
                frame.render_widget(Paragraph::new(error.to_string()).style(BYTE_BODY), body);
            }
            return;
        }
        for row in 0..self.visible_rows {
            if let Err(error) = layout.prepare_native(self.editor.document_mut(), offset) {
                frame.render_widget(
                    Paragraph::new(error.to_string()).style(BYTE_BODY),
                    Rect::new(body.x, body.y + row as u16, body.width, 1),
                );
                break;
            }
            let data = match window.row(self.editor.document_mut(), offset) {
                Ok([]) => break,
                Ok(data) => data,
                Err(error) => {
                    self.notice_view_error(format!("Read failed: {error}"));
                    break;
                }
            };
            let y = body.y + row as u16;
            let extent = layout.consume(data, offset, |source, columns, glyph| {
                let start = offset + source.start as u64;
                let end = offset + source.end as u64;
                let position = FileOffset::new(start);
                let overlaps = |range: FileRange| {
                    range.offset.get() < end && range.end().is_ok_and(|limit| start < limit.get())
                };
                let style = if search_match.is_some_and(overlaps) {
                    SEARCH_HIT
                } else if marked.is_some_and(overlaps) {
                    MARK
                } else {
                    BYTE_BODY
                };
                let style = if style == BYTE_BODY {
                    super::annotations::byte_mark_style(&self.editor, style, position)
                } else {
                    style
                };
                let visible = columns.start.max(scroll)..columns.end.min(right);
                if visible.is_empty() || matches!(glyph, Glyph::Unicode(_)) && visible != columns {
                    return;
                }
                let left = first + visible.start - scroll;
                let width = visible.len();
                self.mouse_map.add(row, left..left + width, position, None);
                let x = body.x + left as u16;
                match glyph {
                    Glyph::Tab => {
                        for column in 0..width {
                            frame.buffer_mut()[(x + column as u16, y)]
                                .set_char(' ')
                                .set_style(style);
                        }
                    }
                    Glyph::Single(character) => {
                        frame.buffer_mut()[(x, y)]
                            .set_char(character)
                            .set_style(style);
                    }
                    Glyph::Converted(characters, _) => {
                        let start = visible.start - columns.start;
                        for (column, &character) in
                            characters[start..start + width].iter().enumerate()
                        {
                            frame.buffer_mut()[(x + column as u16, y)]
                                .set_char(character)
                                .set_style(style);
                        }
                    }
                    Glyph::Unicode(text) => {
                        let buffer = frame.buffer_mut();
                        buffer.set_stringn(x, y, text, width, style);
                        for trailing in 1..width {
                            buffer[(x + trailing as u16, y)].set_style(style);
                        }
                    }
                }
            });
            offset += extent.bytes() as u64;
        }
        self.text.rendered = top..offset;
        // Text measures progress through the last byte of a 16-byte
        // window starting immediately after the displayed rows.
        let end = offset.saturating_add(15);
        self.draw_position(frame, body, end, length);
    }
}

pub(super) fn render_line_feed(frame: &mut Frame<'_>, area: Rect, selected: LineFeed) {
    let content = dialog_surface(
        frame,
        Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        ),
        27,
        8,
        Line::from(" Select \"LineFeed\" ").centered(),
        HEADER,
    )
    .inner(Margin::new(1, 0));
    for (index, label) in LineFeed::LABELS
        .iter()
        .take(usize::from(content.height))
        .enumerate()
    {
        let style = if index == selected.index() {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        let padding = usize::from(content.width.saturating_sub(5) / 2);
        frame.render_widget(
            Paragraph::new(format!("{:padding$}{label}", "")).style(style),
            Rect::new(content.x, content.y + index as u16, content.width, 1),
        );
    }
}
