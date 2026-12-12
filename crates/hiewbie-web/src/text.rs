use hiewbie_core::codepage::{cp437, cp866, pc_glyph};
use hiewbie_core::encoding::{self, CodecBackend, DecodeStatus, DecodedUnit, EncodingId};
use hiewbie_core::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};
use serde::{Deserialize, Serialize};

const TAB_STOP: usize = 8;
const UNWRAPPED_COLUMNS: usize = 512;
const SAMPLE_BYTES: usize = 4096;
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
        id.profile().capabilities.edit.then_some(id)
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
    let mut sample = vec![0; usize::try_from(document.len().min(SAMPLE_BYTES as u64)).unwrap_or(0)];
    let count = document.read_at(FileOffset::new(0), &mut sample)?;
    sample.truncate(count);
    if document.is_empty() {
        // Empty input has no detection evidence; retain the existing UTF-8
        // presentation default for a newly created document.
        return Ok(TextEncoding::Utf8);
    }
    Ok(
        match encoding::detect(&sample, count as u64 == document.len()).encoding {
            Some(EncodingId::UTF8) => TextEncoding::Utf8,
            Some(EncodingId::UTF16LE) => TextEncoding::Utf16Le,
            Some(EncodingId::UTF16BE) => TextEncoding::Utf16Be,
            Some(id) => TextEncoding::Native(id),
            None => TextEncoding::Cp437,
        },
    )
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

    let mut rows = Vec::with_capacity(row_count);
    let mut starts = Vec::with_capacity(row_count);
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
            encoding,
            &native_units,
        );
        if consumed == 0 {
            break;
        }
        rows.push(cells);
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
    let rows = render(
        document,
        start,
        columns,
        MAX_READ_BYTES / columns.max(1),
        0,
        options,
    )?;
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
        let rows = render(
            document,
            origin,
            columns,
            count.saturating_add(1),
            0,
            options,
        )?;
        return Ok(rows.starts.get(count).copied().unwrap_or(origin));
    }
    let start = origin.saturating_sub(MAX_READ_BYTES as u64 - ROW_LOOKAHEAD as u64);
    let rows = render(
        document,
        start,
        columns,
        MAX_READ_BYTES / columns.max(1),
        0,
        options,
    )?;
    let before = rows.starts.partition_point(|offset| *offset < origin);
    Ok(rows
        .starts
        .get(before.saturating_sub(count))
        .copied()
        .unwrap_or(origin))
}

fn consume_row(
    bytes: &[u8],
    absolute: u64,
    columns: usize,
    horizontal: usize,
    options: TextOptions,
    encoding: TextEncoding,
    native_units: &[DecodedUnit],
) -> (Vec<TextCell>, usize) {
    let mut cells = Vec::new();
    let mut index = 0;
    let mut logical_column = 0;
    let limit = if options.wrap {
        columns
    } else {
        UNWRAPPED_COLUMNS
    };
    while index < bytes.len() && logical_column < limit {
        let unit = decode_unit_from(
            &bytes[index..],
            absolute + index as u64,
            encoding,
            native_units,
        );
        let delimiter = delimiter_len(
            unit.character,
            &bytes[index + unit.len..],
            absolute + index as u64 + unit.len as u64,
            options.line_feed,
            encoding,
            native_units,
        );
        if let Some(following) = delimiter {
            index += unit.len + following;
            break;
        }
        let invisible = if matches!(encoding, TextEncoding::Native(_)) {
            native_unit_at(native_units, absolute + index as u64).is_some_and(|decoded| {
                decoded.source.start == absolute + index as u64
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
        let mut width = if unit.character == '\t' && options.tabs {
            TAB_STOP - logical_column % TAB_STOP
        } else {
            1
        };
        if options.wrap && logical_column + width > columns && logical_column != 0 {
            if unit.character == '\t' && options.tabs {
                width = columns - logical_column;
            } else {
                break;
            }
        }
        for column in logical_column..(logical_column + width).min(limit) {
            if column >= horizontal && column < horizontal + columns {
                cells.push(TextCell {
                    text: if unit.character == '\t' && options.tabs {
                        " ".into()
                    } else {
                        if let Some(decoded) = native_unit_at(native_units, absolute + index as u64)
                            .filter(|decoded| decoded.source.start == absolute + index as u64)
                            && decoded.is_valid()
                            && !unit.character.is_control()
                        {
                            decoded
                                .text
                                .chars()
                                .map(|character| {
                                    if encoding::is_display_control(character) {
                                        '·'
                                    } else {
                                        character
                                    }
                                })
                                .collect()
                        } else {
                            display_character(unit, &bytes[index..])
                        }
                    },
                    offset: absolute + index as u64,
                    len: unit.len as u64,
                });
            }
        }
        logical_column += width;
        index += unit.len;
    }
    if index == 0 && !bytes.is_empty() {
        index = 1;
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
