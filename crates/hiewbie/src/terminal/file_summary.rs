//! What a file is: its type and the facts about a program, as `--identify` prints them.
//! Files shows them for the selected row and File information for the open file.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

use hiewbie_core::{ByteSource, Document, FileOffset, summary};

use super::escaped_text;

/// The text of the window while a slow file is read.
pub(super) const READING: &str = "Reading the file type";

/// The labeled rows of a window about the current bytes of a document.
pub(super) fn rows<S: ByteSource>(
    document: &mut Document<S>,
    canceled: &AtomicBool,
) -> Vec<(&'static str, String)> {
    let mut document = Document::new(Watched { document, canceled });
    let mut rows = summary::rows(&mut document);
    for (_, text) in &mut rows {
        *text = escaped_text(text);
    }
    rows
}

/// A document whose reads fail after Esc, so that a long examination ends.
struct Watched<'a, S: ByteSource> {
    document: &'a mut Document<S>,
    canceled: &'a AtomicBool,
}

impl<S: ByteSource> ByteSource for Watched<'_, S> {
    fn len(&self) -> u64 {
        self.document.len()
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        if self.canceled.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.document
            .read_at(offset, out)
            .map_err(|error| io::Error::other(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use hiewbie_core::MemorySource;

    use super::*;

    #[test]
    fn a_canceled_examination_reads_nothing_more() {
        let mut document = Document::new(MemorySource::new(b"%PDF-1.4\n".to_vec()));
        let shown = rows(&mut document, &AtomicBool::new(false));
        assert_eq!(shown, [("Type", "PDF document, version 1.4".to_owned())]);
        let shown = rows(&mut document, &AtomicBool::new(true));
        assert_eq!(shown[0], ("Type", "data".to_owned()));
        assert_eq!(shown[1].0, "Partial");
    }
}
