//! Unicode-to-byte mappings generated from the pinned ICU Windows UCM files.

use super::{ConsoleCodePage, pc_glyph};

const WINDOWS: &[u8] = include_bytes!("windows.bin");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Converter {
    Utf8,
    Table {
        entries: &'static [[u8; 4]],
        fallback: u16,
    },
}

/// A legacy Windows code page with Unicode-to-byte best-fit mappings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LegacyCodePage {
    converter: Converter,
    display: ConsoleCodePage,
}

impl LegacyCodePage {
    /// Select a numeric code page. Host default aliases are resolved by the caller.
    #[must_use]
    pub fn from_number(number: u16) -> Option<Self> {
        if number == 65001 {
            return Some(Self {
                converter: Converter::Utf8,
                display: ConsoleCodePage::Cp437,
            });
        }
        let (pages, mappings) = WINDOWS[2..].split_at(usize::from(read_word(&WINDOWS[..2])) * 8);
        let (pages, _) = pages.as_chunks::<8>();
        let index = pages
            .binary_search_by_key(&number, |entry| read_word(&entry[..2]))
            .ok()?;
        let end =
            |index: usize| u32::from_le_bytes(pages[index][4..8].try_into().unwrap()) as usize;
        let start = index.checked_sub(1).map_or(0, end);
        let (entries, _) = mappings[start..end(index)].as_chunks::<4>();
        Some(Self {
            converter: Converter::Table {
                entries,
                fallback: read_word(&pages[index][2..4]),
            },
            display: ConsoleCodePage::Cp437,
        })
    }

    /// Select how converted bytes are presented without changing their encoding.
    #[must_use]
    pub fn with_display(mut self, display: ConsoleCodePage) -> Self {
        self.display = display;
        self
    }

    /// Present one converted byte using the selected console glyphs.
    #[must_use]
    pub fn glyph(self, byte: u8) -> char {
        if byte.is_ascii() {
            pc_glyph(byte)
        } else {
            self.display.glyph(byte)
        }
    }

    /// Convert one scalar to encoded bytes, using the page's substitute when needed.
    #[must_use]
    pub fn encode(self, character: char, buffer: &mut [u8; 4]) -> &[u8] {
        match self.converter {
            Converter::Utf8 => character.encode_utf8(buffer).as_bytes(),
            Converter::Table { entries, fallback } => {
                let value = mapped_word(entries, character).unwrap_or(fallback);
                let [high, low] = value.to_be_bytes();
                buffer[..2].copy_from_slice(&[high, low]);
                &buffer[usize::from(high == 0)..2]
            }
        }
    }

    /// Convert a character to one byte without substituting an unmapped scalar.
    pub(crate) fn encode_single_byte(self, character: char) -> Option<u8> {
        match self.converter {
            Converter::Table { entries, .. } => u8::try_from(mapped_word(entries, character)?).ok(),
            Converter::Utf8 => character.is_ascii().then_some(character as u8),
        }
    }
}

fn mapped_word(entries: &[[u8; 4]], character: char) -> Option<u16> {
    let scalar = u16::try_from(u32::from(character)).ok()?;
    let index = entries
        .binary_search_by_key(&scalar, |entry| read_word(&entry[..2]))
        .ok()?;
    Some(read_word(&entries[index][2..]))
}

fn read_word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_windows_tables_have_ordered_directory_and_blocks() {
        let count = usize::from(read_word(&WINDOWS[..2]));
        assert_eq!(count, 117);
        let (directory, data) = WINDOWS[2..].split_at(count * 8);
        let mut previous_id = 0;
        let mut start = 0;
        let (pages, _) = directory.as_chunks::<8>();
        for page in pages {
            let id = read_word(&page[..2]);
            let end = u32::from_le_bytes(page[4..8].try_into().unwrap()) as usize;
            assert!(id > previous_id);
            assert!(end > start && end <= data.len() && end.is_multiple_of(4));
            let (entries, remainder) = data[start..end].as_chunks::<4>();
            assert!(remainder.is_empty());
            assert!(
                entries
                    .windows(2)
                    .all(|pair| read_word(&pair[0][..2]) < read_word(&pair[1][..2]))
            );
            previous_id = id;
            start = end;
        }
        assert_eq!(start, data.len());
    }

    #[test]
    fn windows_tables_cover_best_fit_multibyte_and_utf8() {
        let mut buffer = [0; 4];
        for (number, character, expected) in [
            (437, 'Ж', &b"?"[..]),
            (866, 'Ж', &b"\x86"[..]),
            (866, 'é', &b"e"[..]),
            (1251, '░', &b"-"[..]),
            (1251, '€', &b"\x88"[..]),
            (932, 'あ', &b"\x82\xa0"[..]),
            (65001, '🙂', "🙂".as_bytes()),
        ] {
            let page = LegacyCodePage::from_number(number).unwrap();
            assert_eq!(
                page.encode(character, &mut buffer),
                expected,
                "page {number}"
            );
        }
        assert!(LegacyCodePage::from_number(65535).is_none());
    }
}
