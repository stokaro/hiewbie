//! Display maps from independently supplied HIEW 5.40 XLT files.

use crate::codepage::pc_glyph;

const HEADER: usize = 16;
const NAME: usize = 16;
const MAP: usize = 256;
const RECORD: usize = NAME + 3 * MAP;
pub const MAX_XLT_BYTES: usize = HEADER + 15 * RECORD;

/// A named output map. Input and search maps do not affect display.
#[derive(Debug)]
pub struct TranslationTable {
    name: String,
    output: [u8; MAP],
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
}

/// Read the display maps from complete, bounded version 5.40 records.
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
            let mut output = [0; MAP];
            output.copy_from_slice(&record[NAME..NAME + MAP]);
            TranslationTable { name, output }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xlt_uses_only_the_output_map_and_rejects_partial_records() {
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
        assert!(parse_xlt(&bytes[..bytes.len() - 1]).is_err());
        bytes[15] = 0x41;
        assert!(parse_xlt(&bytes).is_err());
        bytes[15] = 0x40;
        bytes.resize(MAX_XLT_BYTES + RECORD, 0);
        assert!(parse_xlt(&bytes).is_err());
    }
}
