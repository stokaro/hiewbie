use super::{
    ByteSource, Document, Error, StringEncoding, StringHit, StringProgress, StringRequest,
    StringScan, StringScope,
};
use crate::codepage::encode_cp437;

const ROW_CHARACTERS: usize = 1024;
const ROWS_PER_STEP: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StringStoreProgress {
    Collecting { scanned: u64, total: u64 },
    Writing { rows: u64 },
    Complete { rows: u64 },
}

/// An independent replay of the current collection, including its scope and
/// filter. The caller stages each output chunk and publishes only on completion.
#[derive(Debug)]
pub struct StringStore {
    scan: StringScan,
    row: usize,
    written: u64,
    legacy: bool,
}

impl StringStore {
    pub(crate) fn new(scan: &StringScan, length: u64) -> Result<Self, Error> {
        let request = StringRequest {
            encoding: scan.encoding.clone(),
            minimum: scan.minimum,
            scope: StringScope::Range(scan.range),
            policy: scan.policy,
            filter: scan.filter.iter().collect(),
        };
        let mut replay = StringScan::new(&request, scan.range, scan.generation, length)?;
        replay.preview_limit = ROW_CHARACTERS;
        Ok(Self {
            scan: replay,
            row: 0,
            written: 0,
            legacy: matches!(request.encoding, StringEncoding::Hiew(_)),
        })
    }

    /// Replace the caller's chunk buffer on each step. After an error or
    /// cancellation the caller discards the entire staged output.
    pub fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
        output: &mut Vec<u8>,
    ) -> Result<StringStoreProgress, Error> {
        output.clear();
        let progress = self.scan.step(document, budget)?;
        if progress == StringProgress::Scanning {
            return Ok(StringStoreProgress::Collecting {
                scanned: self.scan.scanned(),
                total: self.scan.range().len,
            });
        }
        let page = self.scan.hits();
        let count = (page.len() - self.row).min(ROWS_PER_STEP);
        for hit in &page[self.row..self.row + count] {
            store_row(hit, self.legacy, output)?;
        }
        self.row += count;
        self.written += count as u64;
        if self.row == page.len() {
            if progress == StringProgress::Complete {
                return Ok(StringStoreProgress::Complete { rows: self.written });
            }
            self.scan.next_page();
            self.row = 0;
        }
        Ok(StringStoreProgress::Writing { rows: self.written })
    }
}

fn store_row(hit: &StringHit, legacy: bool, output: &mut Vec<u8>) -> Result<(), Error> {
    output.extend_from_slice(format!(" {:08X}: ", hit.range.offset.get()).as_bytes());
    if legacy {
        for character in hit.preview.chars() {
            let byte = encode_cp437(character).ok_or(Error::InvalidPattern(
                "a Strings Store row is outside OEM 437",
            ))?;
            output.push(byte);
        }
    } else {
        output.extend_from_slice(hit.preview.as_bytes());
    }
    if hit.zero_terminated && hit.characters < ROW_CHARACTERS as u64 {
        output.push(0x07);
    }
    output.extend_from_slice(b"\r\n");
    Ok(())
}
