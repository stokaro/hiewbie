//! Byte maps from independently supplied HIEW 5.40 XLT files.

use std::sync::Arc;

use crate::codepage::pc_glyph;

const HEADER: usize = 16;
const NAME: usize = 16;
const MAP: usize = 256;
const RECORD: usize = NAME + 3 * MAP;
pub const MAX_XLT_BYTES: usize = HEADER + 15 * RECORD;

/// A named set of independent display, input, and search case maps.
#[derive(Clone, Debug)]
pub struct TranslationTable {
    name: String,
    output: [u8; MAP],
    input: [u8; MAP],
    search_case: Arc<[u8; MAP]>,
}

impl TranslationTable {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn glyph(&self, source: u8) -> char {
        pc_glyph(self.output[usize::from(source)])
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
        let console = if character.is_ascii() {
            character as u8
        } else {
            (1..=u8::MAX).find(|&byte| pc_glyph(byte) == character)?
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
    let records = records.chunks_exact(RECORD);
    if !records.remainder().is_empty() {
        return Err("truncated XLT table");
    }
    Ok(records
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
            for (map, bytes) in maps.iter_mut().zip(record[NAME..].chunks_exact(MAP)) {
                map.copy_from_slice(bytes);
            }
            let [output, input, search_case] = maps;
            TranslationTable {
                name,
                output,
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
