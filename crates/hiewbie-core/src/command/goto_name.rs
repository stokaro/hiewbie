//! Goto by a name of the user or of the file.

use super::{Command, Effect, FileNameKind};
use crate::annotations::AnnotationValue;
use crate::{ByteSource, Editor, Error, FileOffset, printable_text};

/// Why Goto refuses input that is a name.
pub const NO_SUCH_NAME: &str = "the file has no such name";

impl<S: ByteSource> Editor<S> {
    /// Input that is no address can be a name. Input in double quotes is
    /// always a name, so a name like `Add` stays reachable. A name marks the
    /// start of an instruction, so its offset is the place for the first row.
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
        // Digits, signs and the markers of an address. Other input is a name.
        let digits = |c: char| c.is_ascii_hexdigit() || "tT.:+-%$` ".contains(c);
        match self.named_offset(quoted.unwrap_or(input)) {
            Some(offset) => self
                .dispatch(Command::GotoFileTarget(offset))
                .map(|_| Effect::PositionViewport(offset)),
            None if quoted.is_some() || !input.chars().all(digits) => {
                Err(Error::InvalidGoto(NO_SUCH_NAME))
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
        let mut found: Option<(FileNameKind, FileOffset)> = None;
        self.visit_file_names(|offset, kind, text| {
            if text == name && found.is_none_or(|(known, _)| kind < known) {
                found = Some((kind, offset));
            }
        });
        found.map(|(_, offset)| offset)
    }
}
