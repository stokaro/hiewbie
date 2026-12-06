use hiewbie_core::codepage::{cp437, cp866, pc_glyph};
use hiewbie_core::{ByteSource, Document, Error, FileOffset, MAX_READ_BYTES};
use serde::{Deserialize, Serialize};

const TAB_STOP: usize = 8;
const UNWRAPPED_COLUMNS: usize = 512;
const SAMPLE_BYTES: usize = 4096;
const ROW_LOOKAHEAD: usize = 4;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum TextEncoding {
    #[default]
    Auto,
    Cp437,
    Cp866,
    Utf8,
    Utf16Le,
    Utf16Be,
}

impl TextEncoding {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Cp437 => "CP437",
            Self::Cp866 => "CP866",
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
        }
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
    if sample.starts_with(&[0xff, 0xfe]) {
        return Ok(TextEncoding::Utf16Le);
    }
    if sample.starts_with(&[0xfe, 0xff]) {
        return Ok(TextEncoding::Utf16Be);
    }
    let valid_utf8 = std::str::from_utf8(&sample).is_ok_and(|text| {
        text.chars()
            .all(|character| matches!(character, '\t' | '\r' | '\n') || !character.is_control())
    });
    Ok(if valid_utf8 {
        TextEncoding::Utf8
    } else {
        TextEncoding::Cp437
    })
}

pub(crate) fn resolved_encoding<S: ByteSource>(
    options: TextOptions,
    document: &mut Document<S>,
) -> Result<TextEncoding, Error> {
    match options.encoding {
        TextEncoding::Auto => detected_encoding(document),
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
        let unit = decode_unit(&bytes[index..], absolute + index as u64, encoding);
        let delimiter = delimiter_len(
            unit.character,
            &bytes[index + unit.len..],
            absolute + index as u64 + unit.len as u64,
            options.line_feed,
            encoding,
        );
        if let Some(following) = delimiter {
            index += unit.len + following;
            break;
        }
        if unit.character == '\u{feff}' && !unit.malformed {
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
                        display_character(unit, &bytes[index..])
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
) -> Option<usize> {
    let following =
        (!following.is_empty()).then(|| decode_unit(following, following_offset, encoding));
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

fn decode_unit(bytes: &[u8], offset: u64, encoding: TextEncoding) -> Unit {
    let raw = *bytes.first().unwrap_or(&0);
    match encoding {
        TextEncoding::Auto => unreachable!("auto encoding must be resolved"),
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
        character => character.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::MemorySource;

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
