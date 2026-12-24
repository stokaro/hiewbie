//! Decoders that need a file of the user (ADR 0015, "Configured decoders").
//!
//! The plugin reads the file once and answers with a name, the fixed size of a
//! record and a state for its later calls. The records start at an offset that
//! the user chose, so a row always starts at a record.

use std::sync::Arc;

use super::contributed::printable;
use super::{ContributedArchitecture, ContributedName};
use crate::FileOffset;

/// The most bytes of the file. The plugin gets it as one input.
pub const MAX_DECODER_CONFIG_BYTES: usize = 60 * 1024;
/// The most bytes of the state, which each decode call gets in front of the
/// records. A plugin can use the file itself.
pub const MAX_DECODER_STATE_BYTES: usize = MAX_DECODER_CONFIG_BYTES;
/// The most characters of the name that a configuration has.
pub const MAX_CONFIG_TITLE_CHARS: usize = 60;

/// What a plugin made of the user's file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecoderSetup {
    /// The name of what the file describes, such as a processor.
    pub title: String,
    /// Bytes from one record to the next.
    pub record: u8,
    /// What the plugin wants to have in each decode call.
    pub state: Vec<u8>,
}

/// Check the reply to a configure call against the declaration.
pub fn check_setup(
    architecture: &ContributedArchitecture,
    setup: &DecoderSetup,
) -> Result<(), &'static str> {
    if setup.record == 0 || setup.record > architecture.longest {
        return Err("a record has 1 byte to the declared longest instruction");
    }
    let title = &setup.title;
    if title.is_empty()
        || title.chars().count() > MAX_CONFIG_TITLE_CHARS
        || title.trim() != title
        || !title.chars().all(printable)
    {
        return Err("a configuration needs a name of 1 to 60 printable characters");
    }
    if setup.state.len() > MAX_DECODER_STATE_BYTES {
        return Err("the state of a decoder has at most 60 KiB");
    }
    Ok(())
}

/// The records of a decode call.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RecordWindow<'a> {
    pub state: &'a [u8],
    /// The number of the record at the start of the window.
    pub first: u64,
}

/// A decoder with the file that the user gave it for the open document.
#[derive(Clone, Debug)]
pub(crate) struct Configuration {
    pub decoder: ContributedName,
    /// Where record 0 starts.
    pub origin: FileOffset,
    /// The bytes of the file. The plugin reads them again when it is loaded
    /// again, because another version may answer something else.
    pub file: Arc<[u8]>,
    /// The answer of the loaded plugin, or why it does not take the file.
    pub setup: Result<DecoderSetup, String>,
}

impl Configuration {
    fn record(&self) -> u64 {
        self.setup
            .as_ref()
            .map_or(1, |setup| u64::from(setup.record).max(1))
    }

    /// The number of the record with `offset`, or `None` in front of the
    /// first one.
    pub fn number(&self, offset: FileOffset) -> Option<u64> {
        let at = offset.get().checked_sub(self.origin.get())?;
        Some(at / self.record())
    }

    /// The start of the row with `offset`. In front of record 0 the rows have
    /// the size of a record too, so the first one of the document can be
    /// shorter.
    pub fn row_start(&self, offset: FileOffset) -> FileOffset {
        let record = self.record();
        let phase = self.origin.get() % record;
        let at = offset.get();
        FileOffset::new(match at.checked_sub(phase) {
            Some(after) => at - after % record,
            None => 0,
        })
    }

    /// Bytes from `offset` to the start of the next row.
    pub fn room(&self, offset: FileOffset) -> u64 {
        let record = self.record();
        let phase = self.origin.get() % record;
        match offset.get().checked_sub(phase) {
            Some(after) => record - after % record,
            None => phase - offset.get(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configuration(origin: u64, record: u8) -> Configuration {
        Configuration {
            decoder: ContributedName::parse_architecture("toy.words").unwrap(),
            origin: FileOffset::new(origin),
            file: Arc::default(),
            setup: Ok(DecoderSetup {
                title: "Toy".into(),
                record,
                state: Vec::new(),
            }),
        }
    }

    #[test]
    fn rows_start_at_records_on_both_sides_of_the_origin() {
        let known = configuration(7, 3);
        // The document starts inside a row: 0 | 1 2 3 | 4 5 6 | 7 8 9 | ...
        let starts: Vec<u64> = (0..12)
            .map(|at| known.row_start(FileOffset::new(at)).get())
            .collect();
        assert_eq!(starts, [0, 1, 1, 1, 4, 4, 4, 7, 7, 7, 10, 10]);
        let rooms: Vec<u64> = (0..8).map(|at| known.room(FileOffset::new(at))).collect();
        assert_eq!(rooms, [1, 3, 2, 1, 3, 2, 1, 3]);
        assert_eq!(known.number(FileOffset::new(6)), None);
        assert_eq!(known.number(FileOffset::new(7)), Some(0));
        assert_eq!(known.number(FileOffset::new(12)), Some(1));
        // The last offset of a document does not overflow.
        let last = FileOffset::new(u64::MAX);
        assert!(known.row_start(last).get() <= last.get());
        assert!(known.room(last) <= 3);
        assert_eq!(configuration(5, 1).row_start(last), last);
    }
}
