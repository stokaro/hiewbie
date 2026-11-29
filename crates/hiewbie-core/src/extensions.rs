//! Bounded, data-only extension manifests. Operations execute through Editor.

use crate::Error;

pub const MAX_MANIFEST_BYTES: usize = 1024;
pub const MAX_EXTENSION_BYTES: usize = 64 * 1024;
pub const MAX_LOCAL_EXTENSIONS: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    FirstBlockByte,
    InvertBlock,
}

impl Operation {
    pub const fn description(self) -> &'static str {
        match self {
            Self::FirstBlockByte => "Go to the first byte of the marked block",
            Self::InvertBlock => "Stage a bitwise complement of the marked block",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub operation: Operation,
}

impl Manifest {
    /// Parse one versioned descriptor. Only printable ASCII labels are accepted.
    pub fn parse(input: &str) -> Result<Self, Error> {
        if input.len() > MAX_MANIFEST_BYTES {
            return Err(Error::LimitExceeded {
                resource: "extension manifest",
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let mut lines = input.lines();
        let invalid = |message: &str| Error::Analysis(format!("Extension manifest: {message}"));
        match lines.next() {
            Some("hiewbie-extension 1") => {}
            Some(line) if line.starts_with("hiewbie-extension ") => {
                return Err(invalid("unsupported version"));
            }
            _ => return Err(invalid("missing header")),
        }
        let id = lines
            .next()
            .and_then(|line| line.strip_prefix("id="))
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 32
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
            .ok_or_else(|| invalid("expected a lowercase ASCII id of 1 to 32 characters"))?;
        let name = lines
            .next()
            .and_then(|line| line.strip_prefix("name="))
            .filter(|name| {
                !name.trim().is_empty()
                    && name.len() <= 40
                    && name.bytes().all(|b| (b' '..=b'~').contains(&b))
            })
            .ok_or_else(|| invalid("expected a printable ASCII name of 1 to 40 characters"))?;
        let operation = match lines.next() {
            Some("operation=first-block-byte") => Operation::FirstBlockByte,
            Some("operation=invert-block") => Operation::InvertBlock,
            _ => return Err(invalid("unknown or missing operation")),
        };
        if lines.next().is_some() {
            return Err(invalid("unexpected extra line"));
        }
        Ok(Self {
            id: id.into(),
            name: name.into(),
            operation,
        })
    }
}

/// Entries may only be registered by explicit frontend actions.
#[derive(Default)]
pub struct Catalog {
    local: Vec<Manifest>,
}

pub const BUNDLED: &[(&str, &str, Operation)] = &[
    (
        "first-block-byte",
        "First block byte",
        Operation::FirstBlockByte,
    ),
    ("invert-block", "Invert block bits", Operation::InvertBlock),
];

impl Catalog {
    pub fn len(&self) -> usize {
        BUNDLED.len() + self.local.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn entry(&self, index: usize) -> Option<(&str, Operation)> {
        if let Some((_, name, operation)) = BUNDLED.get(index) {
            return Some((name, *operation));
        }
        self.local
            .get(index.checked_sub(BUNDLED.len())?)
            .map(|entry| (entry.name.as_str(), entry.operation))
    }

    pub fn register(&mut self, input: &str) -> Result<usize, Error> {
        let manifest = Manifest::parse(input)?;
        if BUNDLED.iter().any(|(id, _, _)| *id == manifest.id)
            || self.local.iter().any(|entry| entry.id == manifest.id)
        {
            return Err(Error::Analysis("Extension id is already registered".into()));
        }
        if self.local.len() == MAX_LOCAL_EXTENSIONS {
            return Err(Error::LimitExceeded {
                resource: "local extension catalog",
                limit: MAX_LOCAL_EXTENSIONS,
            });
        }
        let index = self.len();
        self.local.push(manifest);
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Document, Editor, Effect, FileOffset, MemorySource};

    fn module(id: &str, operation: &str) -> String {
        format!("hiewbie-extension 1\nid={id}\nname=Fixture extension\noperation={operation}\n")
    }

    #[test]
    fn catalog_rejects_bad_versions_escapes_duplicate_ids_and_excess_entries() {
        let mut catalog = Catalog::default();
        let initial = catalog.len();
        for invalid in [
            module("has space", "invert-block"),
            module("bad-version", "invert-block").replacen(" 1", " 2", 1),
            module("bad-operation", "run-program"),
            module("ansi", "invert-block").replace("Fixture", "\x1b[31m"),
            module("invert-block", "first-block-byte"),
            "x".repeat(MAX_MANIFEST_BYTES + 1),
        ] {
            assert!(catalog.register(&invalid).is_err());
            assert_eq!(catalog.len(), initial);
        }
        for index in 0..MAX_LOCAL_EXTENSIONS {
            assert_eq!(
                catalog
                    .register(&module(&format!("module-{index}"), "invert-block"))
                    .unwrap(),
                initial + index
            );
        }
        assert!(
            catalog
                .register(&module("overflow", "invert-block"))
                .is_err()
        );
        assert!(catalog.entry(usize::MAX).is_none());
    }

    #[test]
    fn shared_extensions_keep_navigation_and_apply_one_reversible_overwrite() {
        let original = [0x10, 0x12, 0x90, 0xff, 0xaa];
        let mut editor = Editor::new(Document::new(MemorySource::new(original.to_vec())), false);
        assert_eq!(
            editor.dispatch(Command::OpenExtensions).unwrap(),
            Effect::OpenExtensions
        );
        editor.dispatch(Command::Goto(FileOffset::new(3))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        assert!(
            editor
                .dispatch(Command::RunExtension(Operation::InvertBlock))
                .is_err()
        );
        editor.dispatch(Command::Goto(FileOffset::new(1))).unwrap();
        editor.dispatch(Command::ToggleBlock).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(4))).unwrap();

        editor
            .dispatch(Command::RunExtension(Operation::FirstBlockByte))
            .unwrap();
        assert_eq!(editor.cursor().get(), 1);
        editor.dispatch(Command::ReturnNavigation).unwrap();
        assert_eq!(editor.cursor().get(), 4);
        assert!(!editor.document().is_dirty());

        let invert = Command::RunExtension(Operation::InvertBlock);
        editor.dispatch(invert).unwrap();
        assert!(editor.is_editing());
        assert_eq!(editor.cursor().get(), 4);
        let mut bytes = [0; 5];
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, [0x10, 0xed, 0x6f, 0x00, 0xaa]);
        assert!(matches!(
            editor.dispatch(invert),
            Err(Error::EditingInProgress)
        ));
        editor.dispatch(Command::Undo).unwrap();
        assert!(!editor.document().is_dirty());
        editor.dispatch(Command::Redo).unwrap();
        assert!(editor.document().is_dirty());
        editor.dispatch(Command::DiscardEdit).unwrap();
        editor
            .document_mut()
            .read_at(FileOffset::new(0), &mut bytes)
            .unwrap();
        assert_eq!(bytes, original);
    }

    #[test]
    fn denied_and_over_limit_extension_edits_preserve_generation_and_edit_state() {
        for read_only in [true, false] {
            let len = MAX_EXTENSION_BYTES + 1;
            let mut editor =
                Editor::new(Document::new(MemorySource::new(vec![0x21; len])), read_only);
            editor.dispatch(Command::SelectWholeBlock).unwrap();
            let old_generation = editor.document().generation();
            let old_selection = editor.block_selection();
            let error = editor
                .dispatch(Command::RunExtension(Operation::InvertBlock))
                .unwrap_err();
            if read_only {
                assert!(matches!(error, Error::ReadOnly));
            } else {
                assert!(matches!(
                    error,
                    Error::LimitExceeded {
                        resource: "extension block",
                        ..
                    }
                ));
            }
            assert_eq!(editor.document().generation(), old_generation);
            assert_eq!(editor.block_selection(), old_selection);
            assert_eq!(editor.cursor().get(), 0);
            assert!(!editor.document().is_dirty());
            assert!(!editor.is_editing());
        }
    }
}
