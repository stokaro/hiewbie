//! What the values of the offset table point to.

use std::collections::{BTreeMap, BTreeSet};

use crate::formats::{BinaryFormat, StructureKind, StructureStatus};
use crate::{ByteSource, CodeNameSource, Editor, FileOffset};

/// The characters of a text that one row reads.
const TEXT_CHARACTERS: usize = 128;
/// A shorter run of characters is more likely a number or code.
const MIN_TEXT: usize = 4;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PointerNameSource {
    /// The name of the target, set by the user or an extension or exported.
    Name(CodeNameSource),
    /// The row is the pointer slot of this import.
    Import,
    /// The target is the pointer slot of this import.
    ImportSlot,
    /// The target is this string of a PE string table.
    ResourceString { id: u16 },
    /// The target has a zero-terminated text. Only its bytes say so.
    Text { wide: bool },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PointerName {
    /// The stored text. Escape it before display.
    pub text: String,
    pub source: PointerNameSource,
}

/// The printable ASCII characters before a zero, or the first ones of a longer
/// text.
fn text(units: impl Iterator<Item = u16>) -> Option<String> {
    let mut text = String::new();
    for unit in units {
        match u8::try_from(unit).ok()? {
            0 => return (text.len() >= MIN_TEXT).then_some(text),
            byte @ (b' '..=b'~' | b'\t' | b'\n' | b'\r') => text.push(char::from(byte)),
            _ => return None,
        }
    }
    (text.len() == TEXT_CHARACTERS).then_some(text)
}

impl<S: ByteSource> Editor<S> {
    /// Name the targets of pointers, each given by its place and its value.
    /// The value counts as in `CursorOffsetTarget::Absolute`. A pointer
    /// without a checked target in the file has no name.
    pub fn pointer_names(&mut self, pointers: &[(FileOffset, u64)]) -> Vec<Option<PointerName>> {
        let len = self.document().len();
        let targets: Vec<Option<FileOffset>> = pointers
            .iter()
            .map(|&(source, value)| {
                self.absolute_cursor_offset(source, value)
                    .ok()
                    .map(|(target, _)| target)
                    .filter(|target| value != 0 && target.get() < len)
            })
            .collect();
        let wanted: BTreeSet<FileOffset> = targets.iter().copied().flatten().collect();
        let image = !self.decode_context().raw
            && self.executable().is_some_and(|image| {
                matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
            });
        if image {
            self.analysis.load_code_imports(&mut self.document);
        }
        let names = self.names_at(&wanted);
        let strings = if image {
            self.resource_strings_at(&wanted)
        } else {
            BTreeMap::new()
        };
        pointers
            .iter()
            .zip(targets)
            .map(|(&(source, _), target)| {
                if image && let Some(text) = self.import_at(source) {
                    return Some(PointerName {
                        text,
                        source: PointerNameSource::Import,
                    });
                }
                let target = target?;
                if let Some(name) = names.get(&target) {
                    return Some(PointerName {
                        text: name.text.clone(),
                        source: PointerNameSource::Name(name.source.clone()),
                    });
                }
                if !image {
                    return None;
                }
                if let Some(text) = self.import_at(target) {
                    return Some(PointerName {
                        text,
                        source: PointerNameSource::ImportSlot,
                    });
                }
                strings
                    .get(&target)
                    .cloned()
                    .or_else(|| self.text_at(target))
            })
            .collect()
    }

    /// The import whose pointer slot starts at a file offset.
    fn import_at(&self, offset: FileOffset) -> Option<String> {
        let (address, true) = self.analysis.address_at(offset).ok()? else {
            return None;
        };
        let import = self.code_import_name(address)?;
        let library = import.library.as_deref().unwrap_or_default();
        Some(match import.ordinal {
            Some(ordinal) => format!("{library}!#{ordinal}"),
            None => format!("{library}!{}", import.name),
        })
    }

    /// The strings of the PE string tables, at their length words and at
    /// their first characters.
    fn resource_strings_at(
        &self,
        wanted: &BTreeSet<FileOffset>,
    ) -> BTreeMap<FileOffset, PointerName> {
        let mut strings = BTreeMap::new();
        let records = self.executable().map_or(&[][..], |image| &image.records);
        for row in records {
            let (StructureKind::ResourceString { id, .. }, Some(value)) = (row.kind, row.target)
            else {
                continue;
            };
            for offset in [row.record.offset, value.offset] {
                if row.status == StructureStatus::Interpreted && wanted.contains(&offset) {
                    let text = row.detail.clone();
                    let source = PointerNameSource::ResourceString { id };
                    strings.insert(offset, PointerName { text, source });
                }
            }
        }
        strings
    }

    fn text_at(&mut self, offset: FileOffset) -> Option<PointerName> {
        let mut bytes = [0; 2 * TEXT_CHARACTERS];
        let count = self.document.read_at(offset, &mut bytes).ok()?;
        let bytes = &bytes[..count];
        let narrow = bytes.iter().take(TEXT_CHARACTERS).copied().map(u16::from);
        let pairs = bytes.as_chunks::<2>().0;
        let wide = pairs.iter().copied().map(u16::from_le_bytes);
        let (text, wide) = match text(narrow) {
            Some(text) => (text, false),
            None => (text(wide)?, true),
        };
        Some(PointerName {
            text,
            source: PointerNameSource::Text { wide },
        })
    }
}

#[cfg(test)]
#[path = "pointer_names_tests.rs"]
mod tests;
