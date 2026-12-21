//! Check active records without trusting the one-record display cache.

use super::{BTreeMap, Error, Range, Spill, io};

pub(super) fn is_damage(error: &Error) -> bool {
    matches!(error, Error::Io(error) if matches!(error.kind(), io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof))
}

impl Spill {
    pub(in crate::document) fn damage(&self) -> Result<Vec<Range<u64>>, Error> {
        self.clear_cache();
        // One immutable record may supply several clipped or relocated
        // windows. Read it once, but report every affected logical span.
        let mut checked = BTreeMap::new();
        let mut lost = Vec::new();
        for segment in &self.segments {
            let damaged = match checked.entry(segment.at) {
                std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let bad = match self.decode(segment) {
                        Ok(_) => false,
                        Err(error) if is_damage(&error) => true,
                        Err(error) => return Err(error),
                    };
                    *entry.insert(bad)
                }
            };
            if damaged {
                lost.push(segment.first..segment.end);
            }
        }
        Ok(lost)
    }
}
