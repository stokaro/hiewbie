use super::{AssemblyPurpose, Editor, ViewMode};
use crate::{
    BlockPattern, ByteSource, Error, FileOffset, MAX_BLOCK_PATTERN_BYTES, instructions::DecodeMode,
};

impl<S: ByteSource> Editor<S> {
    /// Hex XOR defaults to the 32-bit assembler on an untyped raw file.
    #[must_use]
    pub fn xor_assembly_mode(&self) -> Option<DecodeMode> {
        let context = self.decode_context();
        if context.raw && self.mode == ViewMode::Hex && self.decode_mode_override().is_none() {
            Some(DecodeMode::X86_32)
        } else {
            context
                .mode
                .filter(|mode| mode.is_x86() || *mode == DecodeMode::Aarch64)
        }
    }

    /// Assemble bytes for a pattern draft without modifying the document.
    pub fn assemble_xor_pattern(
        &mut self,
        source: &str,
        position: usize,
    ) -> Result<Vec<u8>, Error> {
        self.check_xor_edit()?;
        if position >= MAX_BLOCK_PATTERN_BYTES {
            return Err(Error::Analysis("The XOR pattern is full".into()));
        }
        let offset = self
            .cursor
            .get()
            .checked_add(position as u64)
            .map(FileOffset::new)
            .ok_or_else(|| Error::Analysis("The XOR pattern address is out of range".into()))?;
        self.assemble_at_offset(source, offset, AssemblyPurpose::XorPattern)?
            .into_iter()
            .next()
            .ok_or_else(|| Error::Analysis("The instruction has no encoding".into()))
    }

    fn check_xor_edit(&self) -> Result<(), Error> {
        self.require_editing()?;
        if self.mode == ViewMode::Text {
            return Err(Error::Analysis("XOR patterns require byte editing".into()));
        }
        Ok(())
    }

    pub(super) fn apply_xor_pattern(
        &mut self,
        pattern: BlockPattern,
        high_digit: Option<u8>,
    ) -> Result<(), Error> {
        self.check_xor_edit()?;
        if high_digit.is_some_and(|digit| digit > 0xf || self.insert_mode) {
            return Err(Error::Analysis(
                "A pending XOR digit requires a single high nibble in overwrite mode".into(),
            ));
        }

        let pattern = pattern.bytes();
        let length = pattern.len() as u64;
        let cursor = self.cursor;
        let document_len = self.document.len();
        let out_of_bounds = || Error::OutOfBounds {
            offset: cursor.get(),
            length,
            document_len,
        };
        let end = cursor
            .get()
            .checked_add(length)
            .filter(|&end| end <= document_len)
            .ok_or_else(out_of_bounds)?;
        let mut bytes = [0; MAX_BLOCK_PATTERN_BYTES];
        let target = &mut bytes[..pattern.len()];
        if self.document.read_at(cursor, target)? != target.len() {
            return Err(out_of_bounds());
        }
        if let Some(digit) = high_digit {
            target[0] = (target[0] & 0x0f) | (digit << 4);
        }
        for (byte, mask) in target.iter_mut().zip(pattern) {
            *byte ^= mask;
        }
        self.document.overwrite(cursor, target)?;
        self.cursor = if self.mode == ViewMode::Hex {
            FileOffset::new(end)
        } else {
            self.clamp(end)
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Document, Effect, MemorySource};

    fn apply(pattern: &[u8], high_digit: Option<u8>) -> Command {
        Command::XorPattern {
            pattern: BlockPattern::new(pattern).unwrap(),
            high_digit,
        }
    }

    #[test]
    fn xor_pattern_advances_and_undoes_one_exact_overwrite() {
        let original = [0x00, 0x01, 0x7f, 0x80, 0xaa, 0x55];
        for mode in [ViewMode::Hex, ViewMode::Code] {
            let mut editor =
                Editor::new(Document::new(MemorySource::new(original.to_vec())), false);
            editor.dispatch(Command::SetMode(mode)).unwrap();
            editor.dispatch(Command::SelectWholeBlock).unwrap();
            editor.dispatch(Command::Goto(FileOffset::new(3))).unwrap();
            editor.dispatch(Command::BeginEdit).unwrap();
            let block = editor.block_selection();
            let command = apply(b"QZ", None);
            assert_eq!(command.request().unwrap().resolve().unwrap(), command);
            assert!(matches!(editor.dispatch(command), Ok(Effect::None)));
            assert_eq!(editor.cursor(), FileOffset::new(5));
            assert_eq!(editor.block_selection(), block);
            let mut bytes = [0; 6];
            editor
                .document
                .read_at(FileOffset::new(0), &mut bytes)
                .unwrap();
            assert_eq!(bytes, [0x00, 0x01, 0x7f, 0xd1, 0xf0, 0x55]);
            assert!(editor.document.is_dirty());
            editor.dispatch(Command::Undo).unwrap();
            assert!(!editor.document.is_dirty());
            editor.dispatch(Command::Redo).unwrap();
            editor
                .document
                .read_at(FileOffset::new(0), &mut bytes)
                .unwrap();
            assert_eq!(bytes, [0x00, 0x01, 0x7f, 0xd1, 0xf0, 0x55]);
            editor.dispatch(Command::DiscardEdit).unwrap();
            editor
                .document
                .read_at(FileOffset::new(0), &mut bytes)
                .unwrap();
            assert_eq!(bytes, original);
        }
    }

    #[test]
    fn xor_pattern_bounds_and_pending_digit_are_atomic() {
        let original = [0x21; MAX_BLOCK_PATTERN_BYTES + 2];
        assert!(BlockPattern::new(&[0; MAX_BLOCK_PATTERN_BYTES + 1]).is_err());
        let mut editor = Editor::new(Document::new(MemorySource::new(original.to_vec())), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        assert!(matches!(
            editor.dispatch(apply(&[1], None)),
            Err(Error::NotEditing)
        ));
        editor.dispatch(Command::BeginEdit).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(3))).unwrap();
        let revision = editor.document.generation();
        let widest = [0xff; MAX_BLOCK_PATTERN_BYTES];
        assert!(matches!(
            editor.dispatch(apply(&widest, Some(0xa))),
            Err(Error::OutOfBounds { .. })
        ));
        assert!(editor.dispatch(apply(&[1], Some(0x10))).is_err());
        assert_eq!(editor.cursor(), FileOffset::new(3));
        assert_eq!(editor.document.generation(), revision);
        assert!(!editor.document.is_dirty());
        editor.dispatch(Command::Goto(FileOffset::new(2))).unwrap();
        editor.dispatch(apply(&widest, Some(0xa))).unwrap();
        let mut bytes = [0; MAX_BLOCK_PATTERN_BYTES + 2];
        editor
            .document
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes[..3], [0x21, 0x21, 0x5e]);
        assert_eq!(bytes[3..], [0xde; MAX_BLOCK_PATTERN_BYTES - 1]);
        assert_eq!(editor.cursor().get(), original.len() as u64);
        editor.dispatch(Command::Undo).unwrap();
        assert!(!editor.document.is_dirty());
    }

    #[test]
    fn raw_hex_xor_assembler_uses_32_bits_and_only_builds_a_draft() {
        let mut editor = Editor::new(Document::new(MemorySource::new(vec![0; 8])), false);
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        assert_eq!(editor.xor_assembly_mode(), Some(DecodeMode::X86_32));
        assert_eq!(editor.assemble_xor_pattern("nop", 0).unwrap(), [0x90]);
        assert!(
            editor
                .assemble_xor_pattern("nop", MAX_BLOCK_PATTERN_BYTES)
                .is_err()
        );
        assert!(!editor.document.is_dirty());
    }
}
