//! The names that a file itself has for its bytes. A name of the user is an
//! alias and never replaces them.

use std::collections::{BTreeMap, BTreeSet};

use crate::formats::{BinaryFormat, StructureKind};
use crate::symbols::SymbolKind;
use crate::{ByteSource, Editor, FileOffset};

/// The table that a name comes from, the first choice first.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FileNameKind {
    Export,
    Symbol,
    Import,
}

impl FileNameKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Export => "Export",
            Self::Symbol => "Symbol",
            Self::Import => "Import",
        }
    }
}

/// A name that the file has for one of its bytes, as the screen shows it.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct FileName {
    pub kind: FileNameKind,
    pub text: String,
}

impl<S: ByteSource> Editor<S> {
    /// Give each name in the tables of the file to `visit`, with its place and
    /// the index of its symbol. A label of a record without a name is no name.
    pub(super) fn visit_file_names(
        &mut self,
        mut visit: impl FnMut(FileOffset, Option<usize>, FileNameKind, &str),
    ) {
        self.refresh_symbols();
        let Some(image) = self.executable() else {
            return;
        };
        // NE, LE and LX keep each name of an ordinal as a record.
        let ordinals = matches!(
            image.format,
            BinaryFormat::Ne | BinaryFormat::Le | BinaryFormat::Lx
        );
        for record in image.records.iter().filter(|_| ordinals) {
            if record.kind == StructureKind::Name
                && let Some(target) = record.target
                && let Some((_, name)) = record.name.split_once(' ')
            {
                visit(target.offset, None, FileNameKind::Export, name);
            }
        }
        let symbols = self.symbols().into_iter().flat_map(|table| &table.entries);
        for (index, symbol) in symbols.enumerate() {
            let kind = match symbol.kind {
                SymbolKind::Export => FileNameKind::Export,
                SymbolKind::Defined => FileNameKind::Symbol,
                _ => FileNameKind::Import,
            };
            if !symbol.label
                && !symbol.name.is_empty()
                && let Ok(offset) = symbol.target.file_offset(image)
            {
                visit(offset, Some(index), kind, &symbol.name);
            }
        }
    }

    /// The names that the file has for the wanted bytes, the exports first and
    /// each kind in lexical order. A raw file has none.
    pub fn file_names(
        &mut self,
        wanted: &BTreeSet<FileOffset>,
    ) -> BTreeMap<FileOffset, Vec<FileName>> {
        let mut found: BTreeMap<FileOffset, BTreeSet<FileName>> = BTreeMap::new();
        if wanted.is_empty() {
            return BTreeMap::new();
        }
        // Without this step a file that was just opened still counts as raw.
        self.refresh_symbols();
        if self.decode_context().raw {
            return BTreeMap::new();
        }
        self.visit_file_names(|offset, _, kind, name| {
            if wanted.contains(&offset) {
                let text = name.to_owned();
                found
                    .entry(offset)
                    .or_default()
                    .insert(FileName { kind, text });
            }
        });
        found
            .into_iter()
            .map(|(offset, names)| (offset, names.into_iter().collect()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use crate::annotations::{AnnotationDomain, AnnotationText, AnnotationValue, TextAnnotation};
    use crate::object_images::{Object, Section, Symbol, linked_object};
    use crate::{
        Command, Document, Editor, FileNameKind, FileOffset, MemorySource, NO_SUCH_NAME, ViewMode,
        macho_dyld, netware_images, symbol_fixtures,
    };

    /// An object file with the function `helper` at 41h.
    fn object() -> Vec<u8> {
        let object = Object {
            machine: 62,
            wide: true,
            big: false,
            flags: 0,
        };
        let section = Section {
            name: ".text",
            code: &[0x90, 0xc3],
            relocated: &[],
        };
        let helper = Symbol {
            name: b"helper",
            kind: 0x02,
            other: 0,
            section: 1,
            value: 1,
        };
        linked_object(object, &[section], &[], &[helper])
    }

    #[test]
    fn a_name_of_the_user_keeps_the_names_of_the_file() {
        for (image, at, kind, text) in [
            (
                symbol_fixtures::pe64(),
                0x200,
                FileNameKind::Export,
                "entry_symbol",
            ),
            (
                symbol_fixtures::pe64(),
                0x360,
                FileNameKind::Import,
                "external",
            ),
            (object(), 0x41, FileNameKind::Symbol, "helper"),
        ] {
            let offset = FileOffset::new(at);
            let mut editor = Editor::new(Document::new(MemorySource::new(image.clone())), false);
            let names = |editor: &mut Editor<MemorySource>| {
                let found = editor.file_names(&BTreeSet::from([offset]));
                let names = found.into_values().flatten();
                names.map(|name| (name.kind, name.text)).collect::<Vec<_>>()
            };
            let known = [(kind, text.to_owned())];
            assert_eq!(names(&mut editor), known, "{at:X}");
            let first = |editor: &mut Editor<MemorySource>| {
                editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
                editor.dispatch(Command::Goto(offset)).unwrap();
                let rows = editor.code_rows(1).unwrap();
                let names = editor.code_names(&rows);
                names.at_row(&rows[0]).map(|name| name.text.clone())
            };
            let before = first(&mut editor);
            // The row of an import or an ELF symbol has no name of its own.
            assert_eq!(before.is_some(), kind == FileNameKind::Export, "{at:X}");
            editor
                .dispatch(Command::SetAnnotationText {
                    kind: TextAnnotation::Name,
                    domain: AnnotationDomain::File,
                    text: AnnotationText::new("Alias").unwrap(),
                    id: None,
                })
                .unwrap();
            // Code shows the alias, and both names lead to the address.
            assert_eq!(first(&mut editor).as_deref(), Some("Alias"));
            assert_eq!(names(&mut editor), known);
            for name in ["Alias", text] {
                editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
                editor.goto_expression(name).unwrap();
                assert_eq!(editor.cursor(), offset, "{name}");
            }
            let entry = &editor.annotations().entries()[0];
            assert!(matches!(entry.value, AnnotationValue::Name(_)));
            let id = entry.id;
            editor.dispatch(Command::RemoveAnnotation(id)).unwrap();
            assert_eq!(first(&mut editor), before);
            assert!(!editor.document().is_dirty());
        }
        // A raw file has no tables.
        let raw = Document::new(MemorySource::new(symbol_fixtures::pe64()));
        let mut editor = Editor::new(raw, false);
        editor.dispatch(Command::SetRaw(true)).unwrap();
        assert!(
            editor
                .file_names(&BTreeSet::from([FileOffset::new(0x200)]))
                .is_empty()
        );
    }

    /// Rebase records, markers of local pointers and headings of tables have
    /// a text in the lists, which names nothing in the file.
    #[test]
    fn a_label_of_a_record_is_no_name_of_its_target() {
        for (image, known, labels) in [
            (macho_dyld::modern(6), "_target", &["Rebase"][..]),
            (macho_dyld::classic(), "_normal", &["Rebase", "LOCAL|ABS"]),
            (
                netware_images::with_shared(0, true).0,
                "",
                &["Shared public table"],
            ),
        ] {
            let all = (0..image.len() as u64).map(FileOffset::new).collect();
            let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
            let names = editor.file_names(&all);
            let names: BTreeSet<_> = names
                .values()
                .flatten()
                .map(|name| &name.text[..])
                .collect();
            assert!(known.is_empty() || names.contains(known), "{names:?}");
            let symbols = &editor.symbols().unwrap().entries;
            let records = &editor.executable().unwrap().records;
            let shown: BTreeSet<String> = symbols
                .iter()
                .filter(|symbol| symbol.label)
                .map(|symbol| symbol.name.clone())
                .chain(records.iter().map(|record| record.name.to_string()))
                .collect();
            for &label in labels {
                assert!(shown.contains(label), "{label}: {shown:?}");
                // The first word of a record is its ordinal in an NE file.
                let tail = label.split_once(' ').map_or(label, |(_, tail)| tail);
                for text in [label, tail] {
                    assert!(!names.contains(text), "{text}: {names:?}");
                    let error = editor.goto_expression(text).unwrap_err().to_string();
                    assert!(error.contains(NO_SUCH_NAME), "{text}: {error}");
                }
            }
        }
    }
}
