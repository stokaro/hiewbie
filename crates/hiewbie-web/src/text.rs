use hiewbie_core::codepage::{cp437, cp866, pc_glyph};
use hiewbie_core::encoding::{self, CodecBackend, DecodeStatus, DecodedUnit, EncodingId};
use hiewbie_core::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const TAB_STOP: usize = 8;
const UNWRAPPED_COLUMNS: usize = 512;
const ROW_LOOKAHEAD: usize = 4;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum TextEncoding {
    #[default]
    Auto,
    Cp437,
    Cp866,
    Utf8,
    Utf16Le,
    Utf16Be,
    Native(EncodingId),
}

impl TextEncoding {
    /// What F7 offers for typed text in Hex and Decode.
    pub(crate) const OUTSIDE_TEXT: [Self; 3] = [Self::Utf8, Self::Utf16Le, Self::Utf16Be];

    /// Catalog aliases and the quick selectors must offer the same F7 controls.
    pub(crate) fn search_profile(self) -> Self {
        match self {
            Self::Native(EncodingId::UTF16LE) => Self::Utf16Le,
            Self::Native(EncodingId::UTF16BE) => Self::Utf16Be,
            Self::Native(id) if id.as_str() == "cp437" => Self::Cp437,
            Self::Native(id) if id.as_str() == "cp866" => Self::Cp866,
            _ => self,
        }
    }

    pub(crate) fn edit_encoding(self) -> Option<EncodingId> {
        let id = match self {
            Self::Auto => return None,
            Self::Cp437 => encoding::resolve("cp437")?,
            Self::Cp866 => encoding::resolve("cp866")?,
            Self::Utf8 => EncodingId::UTF8,
            Self::Utf16Le => EncodingId::UTF16LE,
            Self::Utf16Be => EncodingId::UTF16BE,
            Self::Native(id) => id,
        };
        id.supports_character_edit().then_some(id)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Cp437 => "CP437",
            Self::Cp866 => "CP866",
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Native(id) => id.profile().name,
        }
    }
}

impl Serialize for TextEncoding {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            Self::Auto => "auto",
            Self::Cp437 => "cp437",
            Self::Cp866 => "cp866",
            Self::Utf8 => "utf8",
            Self::Utf16Le => "utf16-le",
            Self::Utf16Be => "utf16-be",
            Self::Native(id) => id.as_str(),
        })
    }
}

impl<'de> Deserialize<'de> for TextEncoding {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Ok(match name.as_str() {
            "auto" => Self::Auto,
            "cp437" => Self::Cp437,
            "cp866" => Self::Cp866,
            "utf8" => Self::Utf8,
            "utf16-le" => Self::Utf16Le,
            "utf16-be" => Self::Utf16Be,
            _ => Self::Native(
                encoding::resolve(&name)
                    .ok_or_else(|| serde::de::Error::custom("unknown native encoding"))?,
            ),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum LineFeed {
    #[default]
    Auto,
    CrLf,
    Cr,
    Lf,
    Null,
}

impl LineFeed {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::CrLf => "CR/LF",
            Self::Cr => "CR",
            Self::Lf => "LF",
            Self::Null => "NULL",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(crate) struct TextOptions {
    pub(crate) encoding: TextEncoding,
    pub(crate) line_feed: LineFeed,
    pub(crate) wrap: bool,
    pub(crate) tabs: bool,
}

impl Default for TextOptions {
    fn default() -> Self {
        Self {
            encoding: TextEncoding::Auto,
            line_feed: LineFeed::Auto,
            wrap: true,
            tabs: true,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TextCell {
    pub(crate) columns: usize,
    pub(crate) text: String,
    pub(crate) offset: u64,
    pub(crate) len: u64,
}

#[derive(Debug)]
pub(crate) struct TextRows {
    pub(crate) rows: Vec<Vec<TextCell>>,
    pub(crate) starts: Vec<u64>,
    pub(crate) end: u64,
}

#[derive(Clone, Copy, Debug)]
struct Unit {
    character: char,
    len: usize,
    malformed: bool,
}

pub(crate) fn detected_encoding<S: ByteSource>(
    document: &mut Document<S>,
) -> Result<TextEncoding, Error> {
    if document.is_empty() {
        // Empty input has no detection evidence; retain the existing UTF-8
        // presentation default for a newly created document.
        return Ok(TextEncoding::Utf8);
    }
    Ok(match document.auto_text_detection()?.encoding {
        Some(EncodingId::UTF8) => TextEncoding::Utf8,
        Some(EncodingId::UTF16LE) => TextEncoding::Utf16Le,
        Some(EncodingId::UTF16BE) => TextEncoding::Utf16Be,
        Some(id) => TextEncoding::Native(id),
        None => TextEncoding::Cp437,
    })
}

pub(crate) fn resolved_encoding<S: ByteSource>(
    options: TextOptions,
    document: &mut Document<S>,
) -> Result<TextEncoding, Error> {
    match options.encoding {
        TextEncoding::Auto => detected_encoding(document),
        TextEncoding::Native(id)
            if matches!(
                id.profile().backend,
                CodecBackend::Utf16Bom | CodecBackend::Utf32Bom
            ) =>
        {
            Ok(TextEncoding::Native(
                encoding::decoder_at(document, id, 0)?.resolved_encoding(),
            ))
        }
        encoding => Ok(encoding),
    }
}

pub(crate) fn render<S: ByteSource>(
    document: &mut Document<S>,
    top: u64,
    columns: usize,
    row_count: usize,
    horizontal: usize,
    options: TextOptions,
) -> Result<TextRows, Error> {
    layout(document, top, columns, row_count, Some(horizontal), options)
}

// Navigation only needs row boundaries. A short line can consume a single
// byte, so a column-based estimate cannot bound the number of preceding rows.
fn layout<S: ByteSource>(
    document: &mut Document<S>,
    top: u64,
    columns: usize,
    row_count: usize,
    horizontal: Option<usize>,
    options: TextOptions,
) -> Result<TextRows, Error> {
    let encoding = resolved_encoding(options, document)?;
    let available = document.len().saturating_sub(top);
    let capacity = usize::try_from(available.min(MAX_READ_BYTES as u64)).unwrap_or(MAX_READ_BYTES);
    let mut bytes = vec![0; capacity];
    let count = document.read_at(FileOffset::new(top), &mut bytes)?;
    bytes.truncate(count);
    let native_units = if let TextEncoding::Native(id) = encoding {
        let mut decoder = encoding::decoder_at(document, id, top)?;
        decoder
            .feed(
                &bytes,
                count as u64 == available,
                encoding::MAX_DECODE_UNITS,
            )
            .map_err(|error| Error::Analysis(error.to_string()))?
            .units
    } else {
        Vec::new()
    };

    let decoder = PageDecoder::new(encoding, &native_units, &bytes, top);
    let mut rows = Vec::new();
    let mut starts = Vec::new();
    let mut index = 0;
    for _ in 0..row_count {
        if index >= bytes.len() {
            break;
        }
        starts.push(top + index as u64);
        let (cells, consumed) = consume_row(
            &bytes[index..],
            top + index as u64,
            columns.max(1),
            horizontal,
            options,
            &decoder,
        );
        if consumed == 0 {
            break;
        }
        if horizontal.is_some() {
            rows.push(cells);
        }
        index += consumed;
    }
    Ok(TextRows {
        rows,
        starts,
        end: top + index as u64,
    })
}

pub(crate) fn align_row<S: ByteSource>(
    document: &mut Document<S>,
    target: u64,
    columns: usize,
    options: TextOptions,
) -> Result<u64, Error> {
    if target == 0 {
        return Ok(0);
    }
    let start = target.saturating_sub(MAX_READ_BYTES as u64 - ROW_LOOKAHEAD as u64);
    let rows = layout(document, start, columns, MAX_READ_BYTES, None, options)?;
    Ok(rows
        .starts
        .iter()
        .copied()
        .zip(rows.starts.iter().copied().skip(1).chain([rows.end]))
        .find_map(|(row, end)| (row <= target && target < end).then_some(row))
        .unwrap_or(target))
}

pub(crate) fn move_rows<S: ByteSource>(
    document: &mut Document<S>,
    origin: u64,
    direction: i8,
    count: usize,
    columns: usize,
    options: TextOptions,
) -> Result<u64, Error> {
    let origin = align_row(document, origin, columns, options)?;
    if direction >= 0 {
        let rows = layout(
            document,
            origin,
            columns,
            count.saturating_add(1),
            None,
            options,
        )?;
        return Ok(rows.starts.get(count).copied().unwrap_or(origin));
    }
    let start = origin.saturating_sub(MAX_READ_BYTES as u64 - ROW_LOOKAHEAD as u64);
    let rows = layout(document, start, columns, MAX_READ_BYTES, None, options)?;
    let before = rows.starts.partition_point(|offset| *offset < origin);
    Ok(rows
        .starts
        .get(before.saturating_sub(count))
        .copied()
        .unwrap_or(origin))
}

struct PageDecoder<'a> {
    encoding: TextEncoding,
    native: &'a [DecodedUnit],
    clusters: Vec<(u64, usize, String)>,
}

impl<'a> PageDecoder<'a> {
    // Segment each bounded page once. Keep only joins across source units.
    // Malformed bytes and invisible units interrupt a run, and the line
    // ending policy must still see CR and LF separately.
    fn new(encoding: TextEncoding, native: &'a [DecodedUnit], bytes: &[u8], top: u64) -> Self {
        let mut decoder = Self {
            encoding,
            native,
            clusters: Vec::new(),
        };
        if matches!(encoding, TextEncoding::Cp437 | TextEncoding::Cp866)
            || (encoding == TextEncoding::Utf8 && bytes.is_ascii())
        {
            return decoder;
        }
        let mut text = String::new();
        let mut ends = Vec::new();
        let mut index = 0;
        while index < bytes.len() {
            let at = top + index as u64;
            let unit = decode_unit_from(&bytes[index..], at, encoding, native);
            if unit.malformed || encoding::is_display_control(unit.character) {
                text.push('\0');
            } else if let Some(decoded) =
                native_unit_at(native, at).filter(|decoded| decoded.source.start == at)
            {
                text.push_str(&decoded.text);
            } else {
                text.push(unit.character);
            }
            index += unit.len;
            ends.push((text.len(), index));
        }
        let mut first = 0;
        let mut last = 0;
        for (start, cluster) in text.grapheme_indices(true) {
            let end = start + cluster.len();
            while ends.get(last).is_some_and(|&(offset, _)| offset < end) {
                last += 1;
            }
            // One decoded source unit may produce more than one scalar.
            if let Some(&(_, source_end)) = ends.get(last).filter(|&&(offset, _)| offset == end) {
                if first < last {
                    let (from, source_start) = if first == 0 { (0, 0) } else { ends[first - 1] };
                    decoder.clusters.push((
                        top + source_start as u64,
                        source_end - source_start,
                        text[from..end].to_owned(),
                    ));
                }
                last += 1;
                first = last;
            }
        }
        decoder
    }

    fn glyph(&self, unit: Unit, raw: &[u8], at: u64) -> (String, usize) {
        if let Ok(index) = self.clusters.binary_search_by_key(&at, |item| item.0) {
            let (_, len, text) = &self.clusters[index];
            return (text.clone(), *len);
        }
        let text = if let Some(decoded) = native_unit_at(self.native, at)
            .filter(|decoded| decoded.source.start == at && decoded.is_valid())
            && !unit.character.is_control()
        {
            decoded
                .text
                .chars()
                .map(|ch| {
                    if encoding::is_display_control(ch) {
                        '·'
                    } else {
                        ch
                    }
                })
                .collect()
        } else {
            display_character(unit, raw)
        };
        (text, unit.len)
    }
}

fn consume_row(
    bytes: &[u8],
    absolute: u64,
    columns: usize,
    horizontal: Option<usize>,
    options: TextOptions,
    decoder: &PageDecoder<'_>,
) -> (Vec<TextCell>, usize) {
    let mut cells = Vec::new();
    let mut index = 0;
    let mut column = 0;
    let limit = if options.wrap {
        columns
    } else {
        UNWRAPPED_COLUMNS
    };
    let encoding = decoder.encoding;
    let native_units = decoder.native;
    while index < bytes.len() {
        let offset = absolute + index as u64;
        let unit = decode_unit_from(&bytes[index..], offset, encoding, native_units);
        if let Some(following) = delimiter_len(
            unit.character,
            &bytes[index + unit.len..],
            offset + unit.len as u64,
            options.line_feed,
            encoding,
            native_units,
        ) {
            index += unit.len + following;
            break;
        }
        if column >= limit {
            break;
        }
        let invisible = if matches!(encoding, TextEncoding::Native(_)) {
            native_unit_at(native_units, offset).is_some_and(|decoded| {
                decoded.source.start == offset
                    && (decoded.status == DecodeStatus::Bom
                        || (decoded.status == DecodeStatus::Control && decoded.text.is_empty()))
            })
        } else {
            unit.character == '\u{feff}' && !unit.malformed
        };
        if invisible {
            index += unit.len;
            continue;
        }
        let tab = unit.character == '\t' && options.tabs;
        // Row navigation does not need a string allocation for each ASCII
        // or raw byte. A non-ASCII page may join ASCII to a following mark.
        let simple = unit.malformed
            || matches!(encoding, TextEncoding::Cp437 | TextEncoding::Cp866)
            || (encoding == TextEncoding::Utf8
                && decoder.clusters.is_empty()
                && unit.character.is_ascii());
        let (mut text, len) = if tab || (horizontal.is_none() && simple) {
            (String::new(), unit.len)
        } else {
            decoder.glyph(unit, &bytes[index..], offset)
        };
        let width = if tab {
            TAB_STOP - column % TAB_STOP
        } else if simple {
            1
        } else {
            let measured = text.width();
            if measured == 0 {
                text = "�".into();
            }
            measured.max(1)
        };
        if !tab && column + width > limit && column != 0 {
            break;
        }
        let next = (column + width).min(limit);
        if let Some(left) = horizontal {
            let visible = column.max(left)..next.min(left.saturating_add(columns));
            if tab || visible.len() < width {
                // A clipped wide glyph cannot be painted in a single cell.
                // Keep the remaining column clickable at the original offset.
                for _ in visible {
                    cells.push(TextCell {
                        text: " ".into(),
                        columns: 1,
                        offset,
                        len: len as u64,
                    });
                }
            } else {
                cells.push(TextCell {
                    text,
                    columns: width,
                    offset,
                    len: len as u64,
                });
            }
        }
        column = next;
        index += len;
    }
    (cells, index)
}

fn delimiter_len(
    character: char,
    following: &[u8],
    following_offset: u64,
    line_feed: LineFeed,
    encoding: TextEncoding,
    native_units: &[DecodedUnit],
) -> Option<usize> {
    let following = (!following.is_empty())
        .then(|| decode_unit_from(following, following_offset, encoding, native_units));
    match line_feed {
        LineFeed::Auto if character == '\r' => Some(
            following
                .filter(|unit| unit.character == '\n')
                .map_or(0, |unit| unit.len),
        ),
        LineFeed::Auto if character == '\n' => Some(0),
        LineFeed::CrLf if character == '\r' => following
            .filter(|unit| unit.character == '\n')
            .map(|unit| unit.len),
        LineFeed::Cr if character == '\r' => Some(0),
        LineFeed::Lf if character == '\n' => Some(0),
        LineFeed::Null if character == '\0' => Some(0),
        _ => None,
    }
}

fn decode_unit_from(
    bytes: &[u8],
    offset: u64,
    encoding: TextEncoding,
    native_units: &[DecodedUnit],
) -> Unit {
    if let Some(unit) =
        native_unit_at(native_units, offset).filter(|unit| unit.source.start <= offset)
    {
        return Unit {
            character: unit.text.chars().next().unwrap_or('\u{feff}'),
            len: (unit.source.end - offset) as usize,
            malformed: !unit.is_valid() || unit.source.start != offset,
        };
    }
    decode_unit(bytes, offset, encoding)
}

fn native_unit_at(units: &[DecodedUnit], offset: u64) -> Option<&DecodedUnit> {
    units.get(units.partition_point(|unit| unit.source.end <= offset))
}

fn decode_unit(bytes: &[u8], offset: u64, encoding: TextEncoding) -> Unit {
    let raw = *bytes.first().unwrap_or(&0);
    match encoding {
        TextEncoding::Auto => unreachable!("auto encoding must be resolved"),
        TextEncoding::Native(id) => encoding::decode_first(id, bytes, offset).map_or(
            Unit {
                character: pc_glyph(raw),
                len: 1,
                malformed: true,
            },
            |unit| Unit {
                character: unit.text.chars().next().unwrap_or('\u{feff}'),
                len: (unit.source.end - unit.source.start) as usize,
                malformed: !unit.is_valid(),
            },
        ),
        TextEncoding::Cp437 => Unit {
            character: cp437(raw),
            len: 1,
            malformed: false,
        },
        TextEncoding::Cp866 => Unit {
            character: cp866(raw),
            len: 1,
            malformed: false,
        },
        TextEncoding::Utf8 => {
            let width = match raw {
                0..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => 1,
            };
            let character = bytes
                .get(..width)
                .and_then(|candidate| std::str::from_utf8(candidate).ok())
                .and_then(|text| text.chars().next());
            character.map_or(
                Unit {
                    character: pc_glyph(raw),
                    len: 1,
                    malformed: true,
                },
                |character| Unit {
                    character,
                    len: width,
                    malformed: false,
                },
            )
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be if offset.is_multiple_of(2) => {
            let Some(pair) = bytes.get(..2) else {
                return Unit {
                    character: pc_glyph(raw),
                    len: 1,
                    malformed: true,
                };
            };
            let word = if encoding == TextEncoding::Utf16Le {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            };
            let mut words = [word, 0];
            let width = if (0xd800..=0xdbff).contains(&word) {
                let Some(next) = bytes.get(2..4) else {
                    return Unit {
                        character: pc_glyph(raw),
                        len: 1,
                        malformed: true,
                    };
                };
                words[1] = if encoding == TextEncoding::Utf16Le {
                    u16::from_le_bytes([next[0], next[1]])
                } else {
                    u16::from_be_bytes([next[0], next[1]])
                };
                4
            } else {
                2
            };
            char::decode_utf16(words[..width / 2].iter().copied())
                .next()
                .and_then(Result::ok)
                .map_or(
                    Unit {
                        character: pc_glyph(raw),
                        len: 1,
                        malformed: true,
                    },
                    |character| Unit {
                        character,
                        len: width,
                        malformed: false,
                    },
                )
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => Unit {
            character: pc_glyph(raw),
            len: 1,
            malformed: true,
        },
    }
}

fn display_character(unit: Unit, raw: &[u8]) -> String {
    if unit.malformed {
        return pc_glyph(raw[0]).to_string();
    }
    match unit.character {
        character if character.is_control() => pc_glyph(raw[0]).to_string(),
        character if encoding::is_display_control(character) => "·".into(),
        character => character.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::MemorySource;

    #[test]
    fn native_registry_renders_exact_utf32_and_cyrillic_source_ranges() {
        for (name, bytes, expected, length) in [
            ("utf-32le", vec![0x42, 0xf6, 1, 0, 0x41, 0, 0, 0], "🙂", 4),
            (
                "windows-1251",
                vec![0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2],
                "П",
                1,
            ),
        ] {
            let mut document = Document::new(MemorySource::new(bytes));
            let options = TextOptions {
                encoding: TextEncoding::Native(encoding::resolve(name).unwrap()),
                ..TextOptions::default()
            };
            let rows = render(&mut document, 0, 20, 2, 0, options).unwrap();
            assert_eq!(rows.rows[0][0].text, expected);
            assert_eq!((rows.rows[0][0].offset, rows.rows[0][0].len), (0, length));
            assert!(!document.is_dirty());
            assert_eq!(document.generation(), 0);
        }
    }

    #[test]
    fn native_stateful_view_restores_designation_before_a_midfile_row() {
        let mut document = Document::new(MemorySource::new(
            b"prefix\0\x1b$B$\x22$\x24$\x26$\x28\x1b(B\0".to_vec(),
        ));
        let options = TextOptions {
            encoding: TextEncoding::Native(encoding::resolve("iso-2022-jp").unwrap()),
            ..TextOptions::default()
        };
        let rows = render(&mut document, 12, 20, 2, 0, options).unwrap();
        assert_eq!(rows.rows[0][0].text, "い");
        assert_eq!((rows.rows[0][0].offset, rows.rows[0][0].len), (12, 2));
    }

    #[test]
    fn browser_text_reuses_decoder_context_beyond_the_cold_seek_window() {
        let id = encoding::resolve("iso-2022-jp").unwrap();
        let options = TextOptions {
            encoding: TextEncoding::Native(id),
            ..TextOptions::default()
        };
        let mut bytes = b"\x1b$B".to_vec();
        bytes.extend(b"$\x22".repeat(encoding::MAX_SEEK_BYTES));
        let mut document = Document::new(MemorySource::new(bytes));
        let before = encoding::MAX_SEEK_BYTES as u64 - 1;
        let after = before + 6;

        assert!(matches!(
            render(&mut document, after, 20, 2, 0, options),
            Err(Error::DecoderCheckpointRequired { encoding, offset })
                if encoding == id && offset.get() == after
        ));
        render(&mut document, before, 20, 2, 0, options).unwrap();
        let rows = render(&mut document, after, 20, 2, 0, options).unwrap();
        assert_eq!(rows.starts[0], after);
        assert_eq!(rows.rows[0][0].text, "あ");
        assert_eq!((rows.rows[0][0].offset, rows.rows[0][0].len), (after, 2));
        assert_eq!(document.generation(), 0);
        assert!(!document.is_dirty());
    }

    #[test]
    fn auto_checks_utf32_bom_before_utf16_and_never_mutates_source() {
        let mut document = Document::new(MemorySource::new(vec![0xff, 0xfe, 0, 0, 0x41, 0, 0, 0]));
        assert_eq!(
            detected_encoding(&mut document).unwrap(),
            TextEncoding::Native(EncodingId::UTF32LE)
        );
        let rows = render(&mut document, 0, 20, 2, 0, TextOptions::default()).unwrap();
        assert_eq!(rows.rows[0][0].text, "A");
        assert_eq!((rows.rows[0][0].offset, rows.rows[0][0].len), (4, 4));
        assert!(!document.is_dirty());
    }

    #[test]
    fn generic_native_unicode_reports_bom_endian_and_defaults_to_big_endian() {
        for (id, little, big, marker, scalar) in [
            (
                EncodingId::UTF16,
                EncodingId::UTF16LE,
                EncodingId::UTF16BE,
                vec![0xff, 0xfe],
                vec![0x41, 0],
            ),
            (
                EncodingId::UTF32,
                EncodingId::UTF32LE,
                EncodingId::UTF32BE,
                vec![0xff, 0xfe, 0, 0],
                vec![0x41, 0, 0, 0],
            ),
        ] {
            let options = TextOptions {
                encoding: TextEncoding::Native(id),
                ..TextOptions::default()
            };
            let mut plain = Document::new(MemorySource::new(scalar.clone()));
            assert_eq!(
                resolved_encoding(options, &mut plain).unwrap(),
                TextEncoding::Native(big)
            );
            let mut source = marker.clone();
            source.extend_from_slice(&scalar);
            let mut marked = Document::new(MemorySource::new(source));
            assert_eq!(
                resolved_encoding(options, &mut marked).unwrap(),
                TextEncoding::Native(little)
            );
            let rows = render(&mut marked, 0, 20, 2, 0, options).unwrap();
            assert_eq!(rows.rows[0][0].text, "A");
            assert_eq!(rows.rows[0][0].offset, marker.len() as u64);
            assert_eq!(marked.generation(), 0);
        }
    }

    #[test]
    fn native_text_hides_only_a_leading_bom_and_preserves_midfile_feff_source_span() {
        for (id, bytes, scalar_bytes) in [
            (
                EncodingId::UTF8,
                vec![0xef, 0xbb, 0xbf, b'A', 0xef, 0xbb, 0xbf, b'B'],
                1,
            ),
            (
                EncodingId::UTF16LE,
                vec![0xff, 0xfe, b'A', 0, 0xff, 0xfe, b'B', 0],
                2,
            ),
            (
                EncodingId::UTF32LE,
                vec![
                    0xff, 0xfe, 0, 0, b'A', 0, 0, 0, 0xff, 0xfe, 0, 0, b'B', 0, 0, 0,
                ],
                4,
            ),
        ] {
            let options = TextOptions {
                encoding: TextEncoding::Native(id),
                ..TextOptions::default()
            };
            let marker_bytes = if id == EncodingId::UTF8 {
                3
            } else {
                scalar_bytes
            };
            let mut document = Document::new(MemorySource::new(bytes));
            let rows = render(&mut document, 0, 20, 2, 0, options).unwrap();
            let cells = &rows.rows[0];
            assert_eq!(
                cells
                    .iter()
                    .map(|cell| cell.text.as_str())
                    .collect::<String>(),
                "A·B"
            );
            assert_eq!(cells[1].offset, marker_bytes + scalar_bytes);
            assert_eq!(cells[1].len, marker_bytes);
            assert_eq!(document.generation(), 0);
            assert!(!document.is_dirty());
        }
    }

    #[test]
    fn renders_selected_encodings_and_preserves_malformed_source_spans() {
        let options = TextOptions {
            encoding: TextEncoding::Utf8,
            ..TextOptions::default()
        };
        let mut document = Document::new(MemorySource::new(b"A\r\n\xF0\x9F\x99\x82\xFFB".to_vec()));
        let rows = render(&mut document, 0, 20, 3, 0, options).unwrap();
        assert_eq!(rows.starts, [0, 3]);
        assert_eq!(rows.rows[0][0].text, "A");
        assert_eq!(
            (rows.rows[1][0].text.as_str(), rows.rows[1][0].len),
            ("🙂", 4)
        );
        assert_eq!(rows.rows[1][1].offset, 7);

        let mut cp866_document = Document::new(MemorySource::new(vec![0x86, b'\n']));
        let rows = render(
            &mut cp866_document,
            0,
            20,
            1,
            0,
            TextOptions {
                encoding: TextEncoding::Cp866,
                ..TextOptions::default()
            },
        )
        .unwrap();
        assert_eq!(rows.rows[0][0].text, "Ж");
    }

    #[test]
    fn h25_graphemes_tabs_and_wide_cells_keep_source_boundaries_across_resize() {
        let sample = "e\u{301}界🙂\tZ\r\nok";
        for (encoding, bytes, offsets) in [
            (
                TextEncoding::Utf8,
                sample.as_bytes().to_vec(),
                [0, 3, 6, 10, 11, 14],
            ),
            (
                TextEncoding::Utf16Le,
                sample.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                [0, 4, 6, 10, 12, 18],
            ),
            (
                TextEncoding::Utf16Be,
                sample.encode_utf16().flat_map(u16::to_be_bytes).collect(),
                [0, 4, 6, 10, 12, 18],
            ),
        ] {
            let mut document = Document::new(MemorySource::new(bytes.clone()));
            let options = TextOptions {
                encoding,
                ..TextOptions::default()
            };
            for columns in [80, 4, 100, 4, 80] {
                let rows = render(&mut document, 0, columns, 6, 0, options).unwrap();
                let first = &rows.rows[0];
                assert_eq!(first[0].text, "e\u{301}");
                assert_eq!((first[0].offset, first[0].len), (0, offsets[1]));
                assert_eq!(
                    (first[1].text.as_str(), first[1].offset),
                    ("界", offsets[1])
                );
                if columns == 4 {
                    assert_eq!(rows.starts, [0, offsets[2], offsets[4], offsets[5]]);
                    assert_eq!(rows.rows[1][0].text, "🙂");
                } else {
                    assert_eq!(rows.starts, [0, offsets[5]]);
                    assert_eq!(first[2].text, "🙂");
                    assert!(
                        first[3..6]
                            .iter()
                            .all(|cell| cell.text == " " && cell.offset == offsets[3])
                    );
                    assert_eq!(first[6].text, "Z");
                }
            }
            assert!(!document.is_dirty());
        }
    }

    #[test]
    fn h25_unwrapped_clipping_keeps_a_blank_hit_for_each_partial_wide_cell() {
        let options = TextOptions {
            encoding: TextEncoding::Utf8,
            wrap: false,
            ..TextOptions::default()
        };
        let mut document = Document::new(MemorySource::new("x界🙂e\u{301}".as_bytes().to_vec()));
        for (left, expected) in [
            (0, [("x", 0, 1), (" ", 1, 3)]),
            (2, [(" ", 1, 3), (" ", 4, 4)]),
            (4, [(" ", 4, 4), ("e\u{301}", 8, 3)]),
        ] {
            let rows = render(&mut document, 0, 2, 1, left, options).unwrap();
            let visible: Vec<_> = rows.rows[0]
                .iter()
                .map(|c| (c.text.as_str(), c.offset, c.len))
                .collect();
            assert_eq!(visible, expected);
            assert!(rows.rows[0].iter().all(|c| c.columns == 1));
        }
        let visible = render(&mut document, 0, 4, 1, 1, options).unwrap();
        assert_eq!(
            visible.rows[0]
                .iter()
                .map(|c| (&*c.text, c.columns))
                .collect::<Vec<_>>(),
            [("界", 2), ("🙂", 2)]
        );
        assert!(!document.is_dirty());
    }

    #[test]
    fn h25_joining_stops_at_malformed_bytes_and_controls() {
        let options = TextOptions {
            encoding: TextEncoding::Utf8,
            ..TextOptions::default()
        };
        let mut document = Document::new(MemorySource::new(
            b"A\x80\xcc\x81\xe2\x80\xae\xcc\x81B".to_vec(),
        ));
        let rows = render(&mut document, 0, 20, 1, 0, options).unwrap();
        assert_eq!(
            rows.rows[0]
                .iter()
                .map(|c| (&*c.text, c.offset, c.len))
                .collect::<Vec<_>>(),
            [
                ("A", 0, 1),
                ("Ç", 1, 1),
                ("�", 2, 2),
                ("·", 4, 3),
                ("�", 7, 2),
                ("B", 9, 1)
            ]
        );
        assert_eq!(rows.end, 10);
        assert!(!document.is_dirty());
    }

    #[test]
    fn h25_exact_width_row_consumes_its_line_ending_without_an_empty_row() {
        let mut document = Document::new(MemorySource::new(b"ABCD\r\nEFGH\n\nI".to_vec()));
        let rows = render(&mut document, 0, 4, 8, 0, TextOptions::default()).unwrap();
        assert_eq!(rows.starts, [0, 6, 11, 12]);
        assert!(rows.rows[2].is_empty());
    }

    #[test]
    fn h25_up_after_many_short_lines_moves_one_row_at_each_width() {
        let mut document = Document::new(MemorySource::new(b"a\n".repeat(1500)));
        for columns in [80, 160, 100] {
            assert_eq!(
                move_rows(&mut document, 2400, -1, 1, columns, TextOptions::default()).unwrap(),
                2398
            );
        }
    }

    #[test]
    fn wraps_tabs_and_moves_by_rendered_rows() {
        let mut document = Document::new(MemorySource::new(b"a\tbcd\nnext".to_vec()));
        let rows = render(&mut document, 0, 4, 4, 0, TextOptions::default()).unwrap();
        assert_eq!(rows.starts, [0, 2, 6]);
        assert_eq!(
            move_rows(&mut document, 0, 1, 2, 4, TextOptions::default()).unwrap(),
            6
        );
        assert_eq!(
            move_rows(&mut document, 6, -1, 1, 4, TextOptions::default()).unwrap(),
            2
        );
    }

    #[test]
    fn decodes_utf16_across_a_readable_row() {
        let mut bytes = vec![0xff, 0xfe];
        for word in "A\r\n🙂B".encode_utf16() {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        let mut document = Document::new(MemorySource::new(bytes));
        let rows = render(&mut document, 0, 20, 3, 0, TextOptions::default()).unwrap();
        assert_eq!(rows.starts, [0, 8]);
        assert_eq!(rows.rows[0][0].text, "A");
        assert_eq!(rows.rows[1][0].text, "🙂");
        assert_eq!(rows.rows[1][0].len, 4);
    }
}
