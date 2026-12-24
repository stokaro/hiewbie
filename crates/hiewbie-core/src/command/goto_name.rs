//! Goto by a name of the user or of the file.

use super::{Command, Effect};
use crate::annotations::AnnotationValue;
use crate::formats::StructureKind;
use crate::symbols::SymbolKind;
use crate::{ByteSource, Editor, Error, FileOffset, printable_text};

impl<S: ByteSource> Editor<S> {
    /// Input that is no address can be a name. Input in double quotes is
    /// always a name, so a name like `Add` stays reachable.
    pub(super) fn or_goto_name(
        &mut self,
        input: &str,
        address: Result<Effect, Error>,
    ) -> Result<Effect, Error> {
        if !matches!(
            address,
            Err(Error::InvalidGoto(_) | Error::UnsupportedAddress)
        ) {
            return address;
        }
        let input = input.trim();
        let quoted = input
            .strip_prefix('"')
            .and_then(|name| name.strip_suffix('"'));
        match self.named_offset(quoted.unwrap_or(input)) {
            Some(offset) => self.dispatch(Command::GotoFileTarget(offset)),
            None if quoted.is_some() => {
                Err(Error::InvalidGoto("no address in the file has this name"))
            }
            None => address,
        }
    }

    /// The file offset of a name as the screen shows it. A name of the user
    /// comes first, then an export, a definition and an import.
    fn named_offset(&mut self, name: &str) -> Option<FileOffset> {
        if name.is_empty() {
            return None;
        }
        let user = self.annotations.entries().iter().rev().find_map(|entry| {
            let AnnotationValue::Name(text) = &entry.value else {
                return None;
            };
            entry.anchor.offset.filter(|_| printable_text(text) == name)
        });
        if let Some(offset) = user {
            return Some(FileOffset::new(offset));
        }
        self.refresh_symbols();
        let image = self.executable()?;
        // NE, LE and LX keep each name of an ordinal as a record.
        let legacy = image
            .records
            .iter()
            .filter(|record| record.kind == StructureKind::Name)
            .filter(|record| {
                record
                    .name
                    .split_once(' ')
                    .is_some_and(|(_, text)| text == name)
            })
            .find_map(|record| record.target);
        if let Some(target) = legacy {
            return Some(target.offset);
        }
        self.symbols()?
            .entries
            .iter()
            .filter(|symbol| symbol.name == name)
            .filter_map(|symbol| {
                let rank = match symbol.kind {
                    SymbolKind::Export => 0,
                    SymbolKind::Defined => 1,
                    _ => 2,
                };
                Some((rank, symbol.target.file_offset(image).ok()?))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, offset)| offset)
    }
}
