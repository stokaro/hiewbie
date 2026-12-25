//! Goto by a name of the user or of the file.

use super::{Command, Effect, FileNameKind};
use crate::annotations::AnnotationValue;
use crate::symbols::{SymbolKind, SymbolTarget};
use crate::{ByteSource, Editor, Error, FileOffset, printable_text};

/// Why Goto refuses input that is a name.
pub const NO_SUCH_NAME: &str = "the file has no such name";

/// Why Goto refuses a name of the user or of an extension without a place.
pub const STALE_NAME: &str = "the name is stale: the file has changed";

/// Where a name leads.
#[derive(Clone, Copy)]
enum NamedPlace {
    /// A name of the user, or a record without a symbol.
    Offset(FileOffset),
    /// A symbol, which also tells the instruction set of its code.
    Symbol(usize),
}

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
        match self.named_place(quoted.unwrap_or(input)) {
            Ok(place) => {
                self.dispatch(match place {
                    NamedPlace::Offset(offset) => Command::GotoFileTarget(offset),
                    NamedPlace::Symbol(index) => Command::GotoSymbol(index),
                })?;
                Ok(Effect::PositionViewport(self.cursor))
            }
            Err(NO_SUCH_NAME) if quoted.is_none() && input.chars().all(digits) => address,
            Err(reason) => Err(Error::InvalidGoto(reason)),
        }
    }

    /// The place of a name as the screen shows it. A name of the user comes
    /// first, then one of an extension, an export, a definition and an import.
    fn named_place(&mut self, name: &str) -> Result<NamedPlace, &'static str> {
        if name.is_empty() {
            return Err(NO_SUCH_NAME);
        }
        self.refresh_analysis();
        // The stored offsets are those of the saved file.
        let moved = self
            .document
            .has_structural_edits()
            .then(|| self.document.source_provenance());
        let len = self.document.len();
        let mut stale = false;
        let mut given: Option<(bool, FileOffset)> = None;
        for entry in self.annotations.entries().iter().rev() {
            let extension = entry.owner.is_some();
            if !matches!(&entry.value, AnnotationValue::Name(text) if printable_text(text) == name)
                || given.is_some_and(|(known, _)| !known || extension)
            {
                continue;
            }
            let anchor = &entry.anchor;
            let offset = match (&moved, anchor.offset) {
                (Some(moved), Some(old)) if !anchor.stale => {
                    moved.rebase(old..old + anchor.length).map(FileOffset::new)
                }
                _ => anchor
                    .resolve(len, self.executable())
                    .map(|range| range.offset),
            };
            match offset {
                Some(offset) => given = Some((extension, offset)),
                None => stale = true,
            }
        }
        if let Some((_, offset)) = given {
            // The user can rename a function of the file.
            let mut place = NamedPlace::Offset(offset);
            self.visit_file_names(|at, symbol, kind, _| {
                if at == offset
                    && kind != FileNameKind::Import
                    && let Some(index) = symbol
                {
                    place = NamedPlace::Symbol(index);
                }
            });
            return Ok(place);
        }
        let mut found: Option<(FileNameKind, NamedPlace)> = None;
        self.visit_file_names(|offset, symbol, kind, text| {
            if text == name && found.is_none_or(|(known, _)| kind < known) {
                let place = symbol.map_or(NamedPlace::Offset(offset), NamedPlace::Symbol);
                found = Some((kind, place));
            }
        });
        if let Some((FileNameKind::Export, place)) = found {
            return Ok(place);
        }
        // A forwarded export has no bytes of its own. It leads to the text with
        // the name of the other module.
        let forwarded = self.symbols().and_then(|table| {
            table.entries.iter().position(|symbol| {
                symbol.kind == SymbolKind::Export
                    && matches!(symbol.target, SymbolTarget::PeExportForwarder(_))
                    && symbol.name == name
            })
        });
        forwarded
            .map(NamedPlace::Symbol)
            .or(found.map(|(_, place)| place))
            .ok_or(if stale { STALE_NAME } else { NO_SUCH_NAME })
    }
}

#[cfg(test)]
mod tests {
    use crate::annotations::{AnnotationDomain, AnnotationText, TextAnnotation};
    use crate::instructions::DecodeMode;
    use crate::object_images::{FIRST_SECTION, Object, Section, Symbol, linked_object};
    use crate::{Command, Document, Editor, FileOffset, MemorySource, ViewMode};

    /// An ARM object file without mapping symbols. `arm_fn` has ARM code at 0,
    /// and `thumb_fn` has Thumb code at 8.
    fn editor() -> Editor<MemorySource> {
        let object = Object {
            machine: 40,
            wide: false,
            big: false,
            flags: 0x0500_0000,
        };
        let section = Section {
            name: ".text",
            // mov r0,#1; bx lr; add.w r0,r0,r0,lsl #1; bx lr; nop
            code: &[
                0x01, 0x00, 0xa0, 0xe3, 0x1e, 0xff, 0x2f, 0xe1, 0x00, 0xeb, 0x40, 0x00, 0x70, 0x47,
                0x00, 0xbf,
            ],
            relocated: &[],
        };
        let symbol = |name, value| Symbol {
            name,
            kind: 0x12,
            other: 0,
            section: 1,
            value,
        };
        let symbols = [symbol(b"arm_fn", 0), symbol(b"thumb_fn", 9)];
        let image = linked_object(object, &[section], &[], &symbols);
        let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
    }

    /// The decoder and the text of the row at the cursor.
    fn shown(editor: &mut Editor<MemorySource>) -> (u64, Option<DecodeMode>, String) {
        let row = editor.code_rows(1).unwrap().remove(0);
        (editor.cursor().get(), row.mode, row.instruction.text)
    }

    #[test]
    fn a_name_opens_the_instruction_set_of_its_symbol() {
        let mut by_name = editor();
        let mut by_list = editor();
        for name in ["thumb_fn", "arm_fn", "\"thumb_fn\""] {
            by_name.goto_expression(name).unwrap();
            by_list.refresh_symbols();
            let index = by_list
                .symbols()
                .unwrap()
                .entries
                .iter()
                .position(|symbol| symbol.name == name.trim_matches('"'))
                .unwrap();
            by_list.dispatch(Command::GotoSymbol(index)).unwrap();
            let (at, mode, text) = shown(&mut by_name);
            assert_eq!((at, mode, text.clone()), shown(&mut by_list), "{name}");
            let (offset, expected) = if name == "arm_fn" {
                (0, DecodeMode::Arm)
            } else {
                (8, DecodeMode::Thumb)
            };
            assert_eq!((at, mode), (FIRST_SECTION + offset, Some(expected)));
            assert_eq!(text.starts_with("add.w"), offset == 8, "{text}");
        }
        // Backspace returns to the listing before the last name.
        by_name.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(shown(&mut by_name).1, Some(DecodeMode::Arm));
    }

    #[test]
    fn an_object_file_without_mapping_symbols_shows_the_conditions_of_an_it_block() {
        // it eq; moveq r0,#1; then ten times movs r0,#1.
        let mut code = vec![0x08, 0xbf];
        code.extend([0x01, 0x20].repeat(11));
        let object = Object {
            machine: 40,
            wide: false,
            big: false,
            flags: 0x0500_0000,
        };
        let section = Section {
            name: ".text",
            code: &code,
            relocated: &[],
        };
        let function = Symbol {
            name: b"thumb_fn",
            kind: 0x12,
            other: 0,
            section: 1,
            value: 1,
        };
        let image = linked_object(object, &[section], &[], &[function]);
        let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.goto_expression("thumb_fn").unwrap();
        let rows = editor.code_rows(12).unwrap();
        assert!(rows.iter().all(|row| !row.thumb_it_unknown));
        let names = rows
            .iter()
            .map(|row| row.instruction.text.split(' ').next().unwrap());
        let expected = ["it", "moveq"].into_iter().chain(["movs"; 10]);
        assert!(names.eq(expected), "{rows:?}");
    }

    #[test]
    fn a_renamed_function_keeps_its_instruction_set() {
        let mut editor = editor();
        let offset = FileOffset::new(FIRST_SECTION + 8);
        editor.dispatch(Command::Goto(offset)).unwrap();
        editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new("triple").unwrap(),
                id: None,
            })
            .unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
        editor.goto_display_expression("triple").unwrap();
        assert_eq!(shown(&mut editor).1, Some(DecodeMode::Thumb));
    }

    fn raw() -> Editor<MemorySource> {
        let bytes = (0..0x40).collect::<Vec<_>>();
        Editor::new(Document::new(MemorySource::new(bytes)), false)
    }

    fn put_name(editor: &mut Editor<MemorySource>, at: u64, name: &str) {
        editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
        editor
            .dispatch(Command::SetAnnotationText {
                kind: TextAnnotation::Name,
                domain: AnnotationDomain::File,
                text: AnnotationText::new(name).unwrap(),
                id: None,
            })
            .unwrap();
    }

    fn goto(editor: &mut Editor<MemorySource>, name: &str) -> Result<u64, String> {
        editor.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
        let result = editor.goto_expression(name);
        let at = editor.cursor().get();
        if result.is_err() {
            assert_eq!(at, 1, "{name}");
        }
        result.map(|_| at).map_err(|error| error.to_string())
    }

    #[test]
    fn a_name_leads_to_its_byte_during_an_edit_and_nowhere_without_it() {
        let mut editor = raw();
        put_name(&mut editor, 3, "three");
        put_name(&mut editor, 8, "spot");
        editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        editor
            .dispatch(Command::InsertFill {
                length: 4,
                byte: 0xaa,
            })
            .unwrap();
        assert_eq!(goto(&mut editor, "three"), Ok(7));
        editor.dispatch(Command::DiscardEdit).unwrap();
        assert_eq!(goto(&mut editor, "three"), Ok(3));

        editor.dispatch(Command::Goto(FileOffset::new(8))).unwrap();
        editor.dispatch(Command::BeginEdit).unwrap();
        editor.dispatch(Command::DeleteBytes(1)).unwrap();
        let stale = |result: Result<u64, String>| result.unwrap_err().contains(super::STALE_NAME);
        assert!(stale(goto(&mut editor, "spot")));
        let mut saved = (0..0x40).collect::<Vec<u8>>();
        saved.remove(8);
        editor.complete_save(MemorySource::new(saved));
        assert!(stale(goto(&mut editor, "spot")));
        assert_eq!(goto(&mut editor, "three"), Ok(3));
    }

    #[test]
    fn a_name_of_the_user_comes_before_one_of_an_extension() {
        let mut editor = raw();
        put_name(&mut editor, 8, "init");
        let owned = |editor: &mut Editor<MemorySource>, at: u64| {
            let mut entries = editor.annotations().entries().to_vec();
            let mut entry = entries[0].clone();
            entry.id = 90;
            entry.anchor.address = at;
            entry.anchor.offset = Some(at);
            entry.owner = Some("nm-names".into());
            entries.push(entry);
            entries
        };
        let entries = owned(&mut editor, 0x20);
        editor.annotations = entries.clone().into();
        assert_eq!(goto(&mut editor, "init"), Ok(8));
        editor.annotations = entries[1..].to_vec().into();
        assert_eq!(goto(&mut editor, "init"), Ok(0x20));
    }

    #[test]
    fn a_stale_name_does_not_hide_the_name_of_the_file() {
        let mut editor = editor();
        put_name(&mut editor, FIRST_SECTION + 2, "thumb_fn");
        assert_eq!(goto(&mut editor, "thumb_fn"), Ok(FIRST_SECTION + 2));
        let mut entries = editor.annotations().entries().to_vec();
        entries[0].anchor.stale = true;
        editor.annotations = entries.into();
        assert_eq!(goto(&mut editor, "thumb_fn"), Ok(FIRST_SECTION + 8));
    }
}
