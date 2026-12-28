//! Names that Decode shows for the addresses of its visible rows.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::CodeRow;
use crate::annotations::AnnotationValue;
use crate::formats::VirtualAddress;
use crate::{ByteSource, Editor, FileOffset};

/// Where a name comes from. The views have different rules for each.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CodeNameSource {
    /// Set or confirmed by the user.
    User,
    /// Added by the extension with this ID.
    Extension(String),
    /// The export table of the image. `data` is true when no executable
    /// section holds the address; the name does not claim code there.
    Export { data: bool },
    /// The symbol table of a Mach-O file.
    Symbol,
    /// A stub or a pointer that the loader binds to a symbol of another file.
    ImportedSymbol,
}

impl CodeNameSource {
    /// Whether the name comes from the symbol table of a Mach-O file.
    #[must_use]
    pub const fn is_symbol(&self) -> bool {
        matches!(self, Self::Symbol | Self::ImportedSymbol)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodeName {
    /// The stored text. Escape it before display.
    pub text: String,
    pub source: CodeNameSource,
}

/// A comment on a byte of a row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodeComment {
    /// The stored text. Escape it before display.
    pub text: String,
    /// The ID of the extension that added it.
    pub owner: Option<String>,
}

/// The names at the starts and operands of one window of rows, and the
/// comments of these rows.
#[derive(Clone, Debug, Default)]
pub struct CodeNames {
    names: BTreeMap<FileOffset, CodeName>,
    comments: BTreeMap<FileOffset, CodeComment>,
    offsets: BTreeMap<VirtualAddress, FileOffset>,
    /// The data operands hold no addresses yet, because the linker adds them.
    unlinked: bool,
}

impl CodeNames {
    /// The name of the first byte of a row. Like HIEW 8.63, a stub has none:
    /// the row shows the symbol that it jumps to.
    #[must_use]
    pub fn at_row(&self, row: &CodeRow) -> Option<&CodeName> {
        self.names
            .get(&row.offset)
            .filter(|name| name.source != CodeNameSource::ImportedSymbol)
    }

    /// The comment on the first commented byte of a row.
    #[must_use]
    pub fn comment(&self, row: &CodeRow) -> Option<&CodeComment> {
        let start = row.offset.get();
        let end = start.saturating_add(row.instruction.length as u64);
        self.comments
            .range(FileOffset::new(start)..FileOffset::new(end))
            .next()
            .map(|(_, comment)| comment)
    }

    /// The name at an address that a row of this window refers to.
    #[must_use]
    pub fn at_address(&self, address: VirtualAddress) -> Option<&CodeName> {
        self.names.get(self.offsets.get(&address)?)
    }

    /// The name at an address in a data operand of this window.
    #[must_use]
    pub fn at_data(&self, address: VirtualAddress) -> Option<&CodeName> {
        self.at_address(address)
            .filter(|name| !self.unlinked || name.source != CodeNameSource::Symbol)
    }
}

/// The addresses in the text of a row.
fn row_addresses(row: &CodeRow) -> impl Iterator<Item = VirtualAddress> {
    let instruction = &row.instruction;
    [
        row.branch_target().map(|target| target.address),
        instruction.address_operand.map(|operand| operand.address()),
        instruction.x86_address_immediate,
        instruction.x86_address_displacement,
    ]
    .into_iter()
    .flatten()
}

impl<S: ByteSource> Editor<S> {
    /// Collect the names and comments for rows of the current revision.
    pub fn code_names(&mut self, rows: &[CodeRow]) -> CodeNames {
        self.code_names_with_definitions(rows, false)
    }

    pub(crate) fn code_names_with_definitions(
        &mut self,
        rows: &[CodeRow],
        readable_names: bool,
    ) -> CodeNames {
        let len = self.document.len();
        let base = self.decode_context().base.get();
        // A 64-bit Mach-O object holds zeros in place of these addresses. In a
        // 32-bit one they are complete.
        let mut found = CodeNames {
            unlinked: self.analysis.has_object_links()
                && self.executable().is_some_and(|image| image.bitness == 64),
            ..CodeNames::default()
        };
        for row in rows {
            for address in row_addresses(row) {
                let offset = if row.mapped && self.executable().is_some() {
                    self.analysis.operand_offset(address, len).ok()
                } else {
                    // A raw file counts from its base, and an unmapped row of
                    // an image shows file offsets.
                    let base = if row.mapped { base } else { 0 };
                    address.get().checked_sub(base).map(FileOffset::new)
                };
                if let Some(offset) = offset.filter(|offset| offset.get() < len) {
                    found.offsets.insert(address, offset);
                }
            }
        }
        let wanted: BTreeSet<FileOffset> = rows
            .iter()
            .map(|row| row.offset)
            .chain(found.offsets.values().copied())
            .collect();
        let shown = |offset: FileOffset| {
            rows.iter().any(|row| {
                offset
                    .get()
                    .checked_sub(row.offset.get())
                    .is_some_and(|byte| byte < row.instruction.length as u64)
            })
        };
        // The latest entry of an address is the one in force.
        for entry in self.annotations.entries().iter().rev() {
            let AnnotationValue::Comment(text) = &entry.value else {
                continue;
            };
            if let Some(offset) = entry.anchor.offset.map(FileOffset::new)
                && !found.comments.contains_key(&offset)
                && shown(offset)
                && entry.anchor.resolve(len, self.executable()).is_some()
            {
                found.comments.insert(
                    offset,
                    CodeComment {
                        text: text.clone(),
                        owner: entry.owner.clone(),
                    },
                );
            }
        }
        found.names = self.names_at(&wanted);
        if readable_names && !self.decode_context().raw {
            self.analysis.prepare_code_definitions(&mut self.document);
            self.analysis.prepare_language_metadata(&mut self.document);
            for offset in wanted {
                if let Some(text) = self.analysis.language_symbol(offset) {
                    found.names.entry(offset).or_insert_with(|| CodeName {
                        text: text.to_owned(),
                        source: CodeNameSource::Symbol,
                    });
                }
            }
        }
        found
    }

    /// The names of the wanted bytes. A name of the user wins over one of an
    /// extension, and both win over the export table.
    pub(super) fn names_at(
        &mut self,
        wanted: &BTreeSet<FileOffset>,
    ) -> BTreeMap<FileOffset, CodeName> {
        let len = self.document.len();
        let mut names: BTreeMap<FileOffset, CodeName> = BTreeMap::new();
        // The latest entry of an address is the one in force.
        for entry in self.annotations.entries().iter().rev() {
            let AnnotationValue::Name(text) = &entry.value else {
                continue;
            };
            let Some(offset) = entry.anchor.offset.map(FileOffset::new) else {
                continue;
            };
            let taken = names
                .get(&offset)
                .is_some_and(|known| known.source == CodeNameSource::User || entry.owner.is_some());
            if taken
                || !wanted.contains(&offset)
                || entry.anchor.resolve(len, self.executable()).is_none()
            {
                continue;
            }
            let source = entry
                .owner
                .clone()
                .map_or(CodeNameSource::User, CodeNameSource::Extension);
            let text = text.clone();
            names.insert(offset, CodeName { text, source });
        }
        if !self.decode_context().raw {
            self.analysis.prepare_code_exports(&mut self.document);
            for &offset in wanted {
                if names.contains_key(&offset) {
                    continue;
                }
                self.analysis
                    .prepare_code_symbol(&mut self.document, offset);
                if let Some(name) = self.name_in_file(offset) {
                    names.insert(offset, name);
                }
            }
        }
        names
    }

    /// Choose whether Decode gives keys to x86 immediates that hold an address.
    /// It does by default.
    pub fn set_immediate_keys(&mut self, shown: bool) {
        self.analysis.encoded_immediates = !shown;
    }

    /// Read the name that `cursor_name` returns.
    pub fn prepare_cursor_name(&mut self) {
        self.analysis.prepare_code_exports(&mut self.document);
        let cursor = self.cursor();
        self.analysis
            .prepare_code_symbol(&mut self.document, cursor);
    }

    /// The export or the symbol at the cursor, after `prepare_cursor_name`. An
    /// edit keeps the names that were read before it.
    #[must_use]
    pub fn cursor_name(&self) -> Option<CodeName> {
        self.name_in_file(self.cursor())
            .filter(|name| name.source != CodeNameSource::ImportedSymbol)
    }

    fn name_in_file(&self, offset: FileOffset) -> Option<CodeName> {
        if !self.is_editing() && !self.analysis.is_current(&self.document) {
            return None;
        }
        if let Some(symbol) = self.analysis.code_symbol(offset) {
            return Some(CodeName {
                text: symbol.name.clone(),
                source: if symbol.import {
                    CodeNameSource::ImportedSymbol
                } else {
                    CodeNameSource::Symbol
                },
            });
        }
        let export = self.analysis.code_export(offset)?;
        Some(CodeName {
            text: export.name.clone(),
            source: CodeNameSource::Export { data: export.data },
        })
    }
}
