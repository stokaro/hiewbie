//! Byte maps from independently supplied HIEW 5.40 XLT files.

use std::sync::Arc;

use crate::codepage::{cp866, pc_glyph};
use crate::encoding::{self, CodecBackend, DecodeStatus, EncodingId};

const HEADER: usize = 16;
const NAME: usize = 16;
const MAP: usize = 256;
const RECORD: usize = NAME + 3 * MAP;
pub const MAX_XLT_BYTES: usize = HEADER + 15 * RECORD;

/// Single-byte OEM console pages supported by the XLT presentation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum XltConsolePage {
    #[default]
    Cp437,
    Cp866,
    /// A native SBCS target after applying the independent XLT output map.
    Native(EncodingId),
}

impl XltConsolePage {
    fn glyph(self, byte: u8) -> char {
        match self {
            Self::Cp866 if byte >= 0x80 => cp866(byte),
            Self::Native(id) => encoding::decode_first(id, &[byte], 0)
                .filter(|unit| unit.status == DecodeStatus::Valid)
                .and_then(|unit| unit.text.chars().next())
                .map_or('�', |character| {
                    if character.is_ascii_control() {
                        pc_glyph(character as u8)
                    } else if encoding::is_display_control(character) {
                        '�'
                    } else {
                        character
                    }
                }),
            _ => pc_glyph(byte),
        }
    }
}

/// A named set of independent display, input, and search case maps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TranslationTable {
    name: String,
    output: [u8; MAP],
    console_page: XltConsolePage,
    input: [u8; MAP],
    search_case: Arc<[u8; MAP]>,
}

impl TranslationTable {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Select the glyphs used for console bytes after applying the output map.
    pub fn set_console_page(&mut self, page: XltConsolePage) {
        // An XLT output is exactly one console byte. Reject multibyte targets
        // without changing the table or its independent input/case maps.
        if matches!(page, XltConsolePage::Native(id) if !matches!(id.profile().backend, CodecBackend::SingleByte(_)))
        {
            return;
        }
        self.console_page = page;
    }

    #[must_use]
    pub fn glyph(&self, source: u8) -> char {
        self.console_page.glyph(self.output[usize::from(source)])
    }

    /// The raw output byte for each possible source byte.
    #[must_use]
    pub fn output_map(&self) -> &[u8; MAP] {
        &self.output
    }

    #[must_use]
    pub fn output_is_reversible(&self) -> bool {
        let mut seen = [false; MAP];
        self.output
            .iter()
            .all(|&byte| !std::mem::replace(&mut seen[usize::from(byte)], true))
    }

    /// Encode a PC console character using the table's input map.
    #[must_use]
    pub fn encode(&self, character: char) -> Option<u8> {
        let console = if let XltConsolePage::Native(id) = self.console_page {
            let mut utf8 = [0; 4];
            let bytes = encoding::encode(id, character.encode_utf8(&mut utf8)).ok()?;
            if bytes.len() != 1 {
                return None;
            }
            bytes[0]
        } else if character.is_ascii() {
            character as u8
        } else {
            (1..=u8::MAX).find(|&byte| self.console_page.glyph(byte) == character)?
        };
        Some(self.input[usize::from(console)])
    }

    /// Clone the immutable case map used for byte-by-byte comparison.
    #[must_use]
    pub fn search_case(&self) -> Arc<[u8; MAP]> {
        Arc::clone(&self.search_case)
    }
}

/// Read the three maps from complete, bounded version 5.40 records.
pub fn parse_xlt(bytes: &[u8]) -> Result<Vec<TranslationTable>, &'static str> {
    let (header, records) = bytes
        .split_at_checked(HEADER)
        .ok_or("truncated XLT header")?;
    if !header.starts_with(b"HiewXlat\0") || header[14..] != [0x05, 0x40] {
        return Err("expected a HiewXlat 5.40 header");
    }
    if bytes.len() > MAX_XLT_BYTES {
        return Err("XLT contains more than 15 tables");
    }
    let (records, tail) = records.as_chunks::<RECORD>();
    if !tail.is_empty() {
        return Err("truncated XLT table");
    }
    Ok(records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let name: String = record[..NAME]
                .iter()
                .copied()
                .take_while(|byte| *byte != 0)
                .map(pc_glyph)
                .collect();
            let name = if name.trim().is_empty() {
                format!("Table {}", index + 1)
            } else {
                name.trim().to_owned()
            };
            let mut maps = [[0; MAP]; 3];
            let (mappings, _) = record[NAME..].as_chunks::<MAP>();
            for (map, bytes) in maps.iter_mut().zip(mappings) {
                map.copy_from_slice(bytes);
            }
            let [output, input, search_case] = maps;
            TranslationTable {
                name,
                output,
                console_page: XltConsolePage::default(),
                input,
                search_case: Arc::new(search_case),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_cyrillic_oem_glyphs_preserve_independent_xlt_maps() {
        let mut bytes = vec![0; HEADER + RECORD];
        bytes[..9].copy_from_slice(b"HiewXlat\0");
        bytes[14..16].copy_from_slice(&[5, 0x40]);
        bytes[HEADER + NAME + 0xff] = 0xef;
        bytes[HEADER + NAME + MAP + 0xef] = 0xff;
        bytes[HEADER + NAME + 2 * MAP + 0xff] = 0xdf;
        let mut table = parse_xlt(&bytes).unwrap().remove(0);

        assert_eq!(table.glyph(0xff), '∩');
        table.set_console_page(XltConsolePage::Cp866);
        assert_eq!(table.glyph(0xff), 'я');
        assert_eq!(table.encode('я'), Some(0xff));
        assert_eq!(table.output_map()[0xff], 0xef);
        assert_eq!(table.search_case()[0xff], 0xdf);
    }

    #[test]
    fn xlt_maps_are_independent_and_partial_records_are_rejected() {
        let mut bytes = vec![0; HEADER + RECORD];
        bytes[..9].copy_from_slice(b"HiewXlat\0");
        bytes[14..16].copy_from_slice(&[5, 0x40]);
        bytes[HEADER..HEADER + 4].copy_from_slice(b"Demo");
        bytes[HEADER + NAME + 0x80] = b'X';
        bytes[HEADER + NAME + MAP + 0x80] = b'Y';
        bytes[HEADER + NAME + 2 * MAP + 0x80] = b'Z';
        let tables = parse_xlt(&bytes).unwrap();
        assert_eq!(tables[0].name(), "Demo");
        assert_eq!(tables[0].glyph(0x80), 'X');
        assert_eq!(tables[0].encode('Ç'), Some(b'Y'));
        assert_eq!(tables[0].encode('Ж'), None);
        assert_eq!(tables[0].search_case()[0x80], b'Z');
        assert!(parse_xlt(&bytes[..bytes.len() - 1]).is_err());
        bytes[15] = 0x41;
        assert!(parse_xlt(&bytes).is_err());
        bytes[15] = 0x40;
        bytes.resize(MAX_XLT_BYTES + RECORD, 0);
        assert!(parse_xlt(&bytes).is_err());
    }
}

#[cfg(test)]
mod native_target_tests {
    use super::*;

    #[test]
    fn native_xlt_target_preserves_input_case_and_output_as_independent_maps() {
        let mut fixture = vec![0; HEADER + RECORD];
        fixture[..9].copy_from_slice(b"HiewXlat\0");
        fixture[14..16].copy_from_slice(&[5, 0x40]);
        for map in 0..3 {
            for byte in 0..256 {
                fixture[HEADER + NAME + map * MAP + byte] = byte as u8;
            }
        }
        // Independent maps: source 11 displays CP866 byte86 (Ж), typing Ж
        // produces22; the search case map independently maps11 to33.
        fixture[HEADER + NAME + 0x11] = 0x86;
        fixture[HEADER + NAME + MAP + 0x86] = 0x22;
        fixture[HEADER + NAME + 2 * MAP + 0x11] = 0x33;
        let mut table = parse_xlt(&fixture).unwrap().remove(0);
        table.set_console_page(XltConsolePage::Native(encoding::resolve("866").unwrap()));
        assert_eq!(table.glyph(0x11), 'Ж');
        assert_eq!(table.encode('Ж'), Some(0x22));
        assert_eq!(table.search_case()[0x11], 0x33);
        assert_eq!(table.encode('€'), None);
        table.set_console_page(XltConsolePage::Native(EncodingId::UTF32LE));
        assert_eq!(table.glyph(0x11), 'Ж');
    }
}
