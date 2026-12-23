//! What a function symbol of 64-bit PowerPC says beyond its address.

use super::Entry;
use crate::FileOffset;
use crate::formats::{Executable, FileRange, VirtualAddress};

pub(super) struct Functions {
    applies: bool,
    descriptors: Option<FileRange>,
}

impl Functions {
    pub(super) fn new(image: &Executable) -> Self {
        Self {
            applies: image.is_powerpc64(),
            descriptors: image.function_descriptors(),
        }
    }

    /// The second version of the ABI keeps the distance of the local entry
    /// point in the upper three bits of `st_other`. Code of the same module
    /// calls that address, because its register r2 is already set.
    fn local_entry(&self, entry: Entry) -> Option<u64> {
        let exponent = entry.other >> 5;
        (self.applies && entry.kind == 2 && matches!(exponent, 2..=6)).then(|| 1 << exponent)
    }

    /// Whether `st_other` has bits that no text explains.
    pub(super) fn has_unknown_bits(&self, entry: Entry) -> bool {
        self.plain(entry).other & !3 != 0
    }

    /// The entry without the bits that [`Self::note`] explains.
    pub(super) fn plain(&self, mut entry: Entry) -> Entry {
        if self.local_entry(entry).is_some() {
            entry.other &= 0x1f;
        }
        entry
    }

    /// Text for the end of a symbol's detail. `offset` is the file offset of
    /// its target.
    pub(super) fn note(&self, entry: Entry, offset: Option<FileOffset>) -> String {
        let descriptor = self
            .descriptors
            .zip(offset)
            .is_some_and(|(range, offset)| range.contains(offset));
        if descriptor {
            return "; function descriptor, which starts with the address of the code".to_owned();
        }
        match self.local_entry(entry) {
            Some(distance) => {
                let local = VirtualAddress::new(entry.value.wrapping_add(distance));
                format!("; local entry point 0x{:X} (+{distance})", local.get())
            }
            None => String::new(),
        }
    }
}
