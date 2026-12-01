//! Signed presentation displacement over an unchanged document address.

use crate::{Error, FileOffset, offset::parse_number};

/// The value typed into the Base prompt before resolving against the view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DisplayBaseRequest {
    Add(u64),
    Subtract(u64),
    CurrentAt(u64),
}

impl DisplayBaseRequest {
    /// Parse a signed hexadecimal adjustment or a `*target` anchoring the cursor.
    /// The ordinary decimal suffix `t` is also accepted.
    pub fn parse(input: &str) -> Result<Self, Error> {
        let input = input.trim();
        if let Some(target) = input.strip_prefix('*') {
            parse_number(target).map(Self::CurrentAt)
        } else if let Some(delta) = input.strip_prefix('-') {
            parse_number(delta).map(Self::Subtract)
        } else {
            parse_number(input.strip_prefix('+').unwrap_or(input)).map(Self::Add)
        }
    }

    pub(super) fn resolve(self, current: u64) -> DisplayBase {
        let delta = match self {
            Self::Add(value) => i128::from(value),
            Self::Subtract(value) => -i128::from(value),
            Self::CurrentAt(target) => i128::from(target) - i128::from(current),
        };
        DisplayBase(delta)
    }
}

/// A presentation-only adjustment, independent of the file and decoder bases.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DisplayBase(i128);

impl DisplayBase {
    #[must_use]
    pub const fn delta(self) -> i128 {
        self.0
    }

    /// Reapply the resolved displacement independently of the current cursor.
    #[must_use]
    pub const fn absolute_request(self) -> DisplayBaseRequest {
        // Resolving a request can only produce a difference of two u64 values.
        let magnitude = self.0.unsigned_abs() as u64;
        if self.0 < 0 {
            DisplayBaseRequest::Subtract(magnitude)
        } else {
            DisplayBaseRequest::Add(magnitude)
        }
    }

    /// Return a signed presentation coordinate without truncating the file address.
    #[must_use]
    pub const fn apply(self, address: u64) -> i128 {
        // The adjustment and address are each at most u64::MAX in magnitude.
        self.0 + address as i128
    }

    pub(super) fn file_offset(self, address: u64) -> Result<FileOffset, Error> {
        u64::try_from(i128::from(address) - self.0)
            .map(FileOffset::new)
            .map_err(|_| Error::InvalidGoto("display address is outside the file offset range"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Command, Document, Editor, Effect, FileOffset, MemorySource, ViewMode,
        formats::VirtualAddress,
    };

    #[test]
    fn display_base_requests_parse_signed_values_and_keep_full_precision() {
        for (expression, expected) in [
            ("100", DisplayBaseRequest::Add(0x100)),
            ("+0x100", DisplayBaseRequest::Add(0x100)),
            ("-12t", DisplayBaseRequest::Subtract(12)),
            (" *95 ", DisplayBaseRequest::CurrentAt(0x95)),
            ("*0", DisplayBaseRequest::CurrentAt(0)),
        ] {
            assert_eq!(DisplayBaseRequest::parse(expression).unwrap(), expected);
        }
        for expression in [
            "",
            "-",
            "+",
            "*",
            "**0",
            "*-1",
            "0x",
            "1:2",
            "10000000000000000",
        ] {
            assert!(
                DisplayBaseRequest::parse(expression).is_err(),
                "{expression}"
            );
        }
        for (request, cursor) in [
            (DisplayBaseRequest::CurrentAt(0), u64::MAX),
            (DisplayBaseRequest::CurrentAt(u64::MAX), 0),
        ] {
            let base = request.resolve(cursor);
            assert_eq!(base.absolute_request().resolve(0x200), base);
        }
        assert_eq!(
            DisplayBaseRequest::CurrentAt(0x95)
                .resolve(0x12345)
                .apply(0x12345),
            0x95
        );
        assert_eq!(
            DisplayBaseRequest::Add(u64::MAX).resolve(0).apply(u64::MAX),
            2 * i128::from(u64::MAX)
        );
        assert_eq!(
            DisplayBaseRequest::Subtract(u64::MAX).resolve(0).apply(0),
            -i128::from(u64::MAX)
        );
    }

    #[test]
    fn display_base_projects_physical_pe_offsets_and_preserves_mapped_navigation() {
        let original = crate::symbol_fixtures::pe64();
        let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), true);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::GotoEntry).unwrap();
        let offset = editor.cursor();
        let context = editor.decode_context();
        let generation = editor.document().generation();
        let (address, mapped) = editor.view_address(offset);
        assert!(mapped);
        assert_eq!(address, 0x1_4000_1000);
        let rows = editor.code_rows(2).unwrap();
        assert_eq!(
            rows[0].instruction.direct_branch.unwrap().address.get(),
            address + 6
        );
        assert_eq!(
            editor.dispatch(Command::OpenDisplayBase).unwrap(),
            Effect::OpenDisplayBase
        );
        editor
            .dispatch(Command::SetDisplayBase(DisplayBaseRequest::CurrentAt(
                0x100,
            )))
            .unwrap();
        assert_eq!(editor.presentation_address(offset), (0x100, false));
        assert_eq!(editor.cursor(), offset);
        assert_eq!(editor.decode_context(), context);
        assert_eq!(editor.view_address(offset), (offset.get(), false));
        editor.dispatch(Command::FollowBranch(1)).unwrap();
        assert_eq!(editor.cursor().get(), offset.get() + 6);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), offset);
        editor
            .dispatch(Command::GotoVirtual(VirtualAddress::new(address + 6)))
            .unwrap();
        assert_eq!(editor.cursor().get(), offset.get() + 6);
        editor.goto_expression("200").unwrap();
        assert_eq!(editor.cursor(), offset);
        editor.goto_display_expression("106").unwrap();
        assert_eq!(editor.cursor().get(), offset.get() + 6);
        editor.goto_display_expression("-6").unwrap();
        assert_eq!(editor.cursor(), offset);
        editor.goto_display_expression(".140001006").unwrap();
        assert_eq!(editor.cursor().get(), offset.get() + 6);
        for invalid in ["FFFFFFFFFFFFFFFF", "FFFFFFFFFFFFFFFFF", "not an offset"] {
            assert!(editor.goto_display_expression(invalid).is_err());
            assert_eq!(editor.cursor().get(), offset.get() + 6);
        }
        editor.dispatch(Command::SetMode(ViewMode::Hex)).unwrap();
        assert_eq!(editor.view_address(offset), (offset.get(), false));
        assert_eq!(editor.presentation_address(offset), (0x100, false));
        editor.dispatch(Command::ToggleFileOffsets).unwrap();
        assert_eq!(
            editor.presentation_address(offset),
            (i128::from(address), true)
        );
        editor.dispatch(Command::ToggleFileOffsets).unwrap();
        assert_eq!(editor.presentation_address(offset), (0x100, false));
        editor.dispatch(Command::SetMode(ViewMode::Text)).unwrap();
        assert_eq!(editor.view_address(offset), (offset.get(), false));
        assert!(editor.dispatch(Command::OpenDisplayBase).is_err());
        assert_eq!(editor.presentation_address(offset), (0x100, false));
        assert_eq!(editor.document().generation(), generation);
        assert!(!editor.document().is_dirty());
        let mut unchanged = vec![0; original.len()];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut unchanged)
            .unwrap();
        assert_eq!(unchanged, original);
    }

    #[test]
    fn display_base_keeps_the_raw_decoder_base_independent() {
        let mut editor = Editor::new(Document::new(MemorySource::new(vec![0x90; 16])), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::SetRawBase(VirtualAddress::new(0x4000)))
            .unwrap();
        editor.goto_expression("8").unwrap();
        let offset = editor.cursor();
        editor
            .dispatch(Command::SetDisplayBase(DisplayBaseRequest::CurrentAt(0)))
            .unwrap();
        assert_eq!(editor.view_address(offset), (0x4008, true));
        assert_eq!(editor.presentation_address(offset), (0, false));
        assert_eq!(editor.presentation_address(FileOffset::new(0)), (-8, false));
        editor.goto_display_expression("0").unwrap();
        assert_eq!(editor.cursor(), offset);
        editor
            .dispatch(Command::SetDisplayBase(DisplayBaseRequest::CurrentAt(0x10)))
            .unwrap();
        assert_eq!(editor.presentation_address(offset), (0x10, false));
        assert_eq!(editor.cursor(), offset);
        assert_eq!(editor.decode_context().base.get(), 0x4000);
        editor.dispatch(Command::BeginEdit).unwrap();
        assert!(
            editor
                .dispatch(Command::SetDisplayBase(DisplayBaseRequest::Add(0)))
                .is_err()
        );
        editor.dispatch(Command::DiscardEdit).unwrap();
        assert_eq!(editor.presentation_address(offset), (0x10, false));
        assert!(editor.goto_display_expression("0").is_err());
        assert_eq!(editor.cursor(), offset);
    }
}
