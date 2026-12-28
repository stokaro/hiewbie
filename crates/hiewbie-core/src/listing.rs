//! The rows of Decode as HIEW 8.63 writes them. The terminal, a printed block
//! and the browser take the text of their rows from here and add the colors.

mod aarch64;
mod arm;
mod columns;
mod details;
mod names;
mod offsets;
mod text;

pub use columns::{ByteWindow, OpcodeColumn, RowColumns, RowStart, bundle_joint};
pub use names::{row_label, shorten_name};
pub(crate) use offsets::{CodeOffsets, FieldSite};
pub(crate) use text::data_text;
pub use text::{TextKind, TextPart};

use crate::formats::Executable;
use crate::instructions::spelling::PROCEDURE_SEPARATOR;
use crate::instructions::{AddressOperand, BundleRow, DecodeMode};
use crate::{ByteSource, CodeNames, CodeRow, DecodeContext, DisplayBase, Editor, printable_text};
use names::{NameView, RowNames, code_name_text};
use text::{OperandLabel, OperandLayout, ends_procedure, instruction_parts};

fn printable(text: &str) -> String {
    printable_text(text).into_owned()
}

/// Whether HIEW writes `value` in two groups of eight digits.
#[must_use]
pub const fn wide_display_address(value: i128) -> bool {
    value.unsigned_abs() > u32::MAX as u128
}

/// An address with `marker` in the place of its sign. A negative one or one
/// without a representation has the same width.
#[must_use]
pub fn display_address(value: i128, marker: char, wide: bool) -> String {
    let Ok(magnitude) = u64::try_from(value.unsigned_abs()) else {
        return if wide {
            "!????????`????????"
        } else {
            "!????????"
        }
        .into();
    };
    let marker = if value < 0 { '-' } else { marker };
    format!("{marker}{}", address_digits(magnitude, wide))
}

#[must_use]
pub fn address_digits(value: u64, wide: bool) -> String {
    if wide {
        format!("{:08X}`{:08X}", value >> 32, value as u32)
    } else {
        format!("{:08X}", value as u32)
    }
}

/// The names of ordinals that the user loaded with Alt+F5.
pub trait OrdinalNames: Sync {
    fn ordinal_name(&self, module: &str, ordinal: u16) -> Option<&str>;
}

/// A frontend without a table of ordinals.
impl OrdinalNames for () {
    fn ordinal_name(&self, _: &str, _: u16) -> Option<&str> {
        None
    }
}

/// The settings of the user for the text of a row.
#[derive(Clone, Copy)]
pub struct RowSettings<'a> {
    /// Alt+F11 has not hidden the names.
    pub symbolic: bool,
    /// Shorten long names and render readable compiler symbols.
    pub readable_names: bool,
    pub ordinals: &'a dyn OrdinalNames,
}

/// The room for the text of a row.
#[derive(Clone, Copy)]
pub struct InstructionLayout {
    pub wide_address: bool,
    pub compact: bool,
    /// Cells from the mnemonic column to the edge of the screen. The operands
    /// of a row with a key are cut to them, and the key is not.
    pub text_width: usize,
}

pub struct CodeRows<'a, S: ByteSource> {
    editor: &'a Editor<S>,
    settings: RowSettings<'a>,
    names: CodeNames,
    offsets: CodeOffsets<'a>,
    /// The address column shows file offsets, with or without a base.
    file_offsets: bool,
    show_virtual: bool,
    /// A format, a raw base, an extension's map or a decoder that counts in
    /// words gives the addresses.
    addressed: bool,
    pub context: DecodeContext,
    pub editing: bool,
    pub base: DisplayBase,
    pub image: Option<&'a Executable>,
}

/// Read the names for `rows`. The rows are ready for [`CodeRows`] after this.
pub fn read_names<S: ByteSource>(
    editor: &mut Editor<S>,
    symbolic: bool,
    readable_names: bool,
    rows: &[CodeRow],
) -> CodeNames {
    if !symbolic {
        return CodeNames::default();
    }
    // HIEW 8.63 also names imports beside file offsets, but not in edit.
    if !editor.is_editing() && !editor.decode_context().raw {
        editor.prepare_code_imports(rows);
    }
    editor.code_names_with_definitions(rows, readable_names)
}

impl<'a, S: ByteSource> CodeRows<'a, S> {
    pub fn new(editor: &'a Editor<S>, settings: RowSettings<'a>, names: CodeNames) -> Self {
        let context = editor.decode_context();
        let editing = editor.is_editing();
        let base = editor.display_base();
        let based = base.delta() != 0;
        let shows_offsets = !editing && editor.shows_file_offsets();
        let image = editor.executable();
        let offsets = CodeOffsets::of(editor);
        Self {
            settings,
            names,
            offsets,
            file_offsets: shows_offsets || based,
            show_virtual: !editing && !shows_offsets && !based,
            addressed: !context.raw
                || context.base.get() != 0
                || editor.address_map().is_some()
                || editor.address_unit() > 1,
            context,
            editing,
            base,
            image,
            editor,
        }
    }

    pub fn into_names(self) -> CodeNames {
        self.names
    }

    /// Whether the row shows a local address.
    pub fn mapped(&self, row: &CodeRow) -> bool {
        row.mapped && self.show_virtual && self.addressed
    }

    /// The number in the address column.
    pub fn address(&self, row: &CodeRow) -> i128 {
        self.base.apply(if self.show_virtual {
            let address = row.instruction.address.get();
            self.editor
                .unit_address(address, row.mapped)
                .unwrap_or(address)
        } else {
            row.offset.get()
        })
    }

    pub fn bundle_row(&self, row: &CodeRow) -> Option<BundleRow> {
        self.editor.bundle_row(row)
    }

    /// The name at the address of the row.
    pub fn name(&self, row: &CodeRow) -> Option<String> {
        self.row_name(row, self.settings.readable_names)
    }

    fn row_name(&self, row: &CodeRow, readable_names: bool) -> Option<String> {
        // HIEW 8.63 names LE and LX entries only beside local addresses,
        // and NE entries in every view. Its NE row also shows the byte
        // after the name, which the owner chose to omit (NE-02).
        let entry_name = self
            .image
            .filter(|_| self.settings.symbolic && !self.context.raw)
            .and_then(|image| {
                image
                    .linear_export_name_at(row.offset)
                    .filter(|_| self.mapped(row))
                    .or_else(|| image.ne_export_name_at(row.offset))
            });
        self.names
            .at_row(row)
            .map(|name| code_name_text(name, readable_names, self.image))
            .or_else(|| entry_name.map(printable))
    }

    fn operand_label(&self, row: &CodeRow) -> Option<OperandLabel<'a>> {
        let editor = self.editor;
        let mapped = self.mapped(row);
        let symbolic = self.settings.symbolic && !self.context.raw;
        if self.show_virtual
            && !self.context.raw
            && mapped
            && let Some((module, ordinal)) =
                self.image.and_then(|image| row.ne_ordinal_import(image))
        {
            return Some(OperandLabel::Ne(
                self.settings
                    .ordinals
                    .ordinal_name(module, ordinal)
                    .map_or_else(|| format!("{}.{ordinal}", printable(module)), printable),
            ));
        }
        if symbolic
            && !self.editing
            && row.mapped
            && row.mode.is_some_and(DecodeMode::is_x86)
            && (self.show_virtual || !row.instruction.x86_rip_relative)
            && let Some(
                AddressOperand::Memory(address) | AddressOperand::Indirect { slot: address, .. },
            ) = row.operand
            && let Some(import) = editor.code_import_name(address)
        {
            return Some(OperandLabel::Pe(import));
        }
        // CodeRow.operand is reserved for file-backed targets. An encoded
        // address can also name a virtual-only location.
        if !(symbolic && mapped) {
            return None;
        }
        row.instruction
            .address_operand
            .map(AddressOperand::address)
            .or_else(|| row.instruction.direct_branch.map(|target| target.address))
            .and_then(|address| editor.virtual_name(address))
            .map(OperandLabel::Virtual)
    }

    /// The descriptive label placed at the start of a checked section.
    pub fn section_label(&self, row: &CodeRow) -> Option<String> {
        let (file, section) = self.editor.code_section(row.offset)?;
        (file.offset == row.offset).then(|| format!("{},{}", section.segment, section.name))
    }

    /// The instruction with its operands, keys and comment.
    pub fn instruction(&self, row: &CodeRow, layout: InstructionLayout) -> Vec<TextPart> {
        let mut parts = self.operation(row, layout, false);
        let comment = self.comment(row);
        // HIEW 8.63 writes a comment in place of the separator.
        if comment.is_none()
            && self.context.mode.is_some_and(DecodeMode::is_x86)
            && ends_procedure(&row.instruction, self.context.mode)
        {
            parts.extend([TextPart::plain(" ; "), TextPart::plain(PROCEDURE_SEPARATOR)]);
        }
        // The comment follows the keys, and the right edge cuts it.
        if let Some(note) = comment {
            // In 8.63 it continues the white of a character comment.
            let continues = parts
                .last()
                .is_some_and(|part| part.kind == TextKind::Comment);
            let (sign, kind) = if continues {
                (TextKind::CommentSign, TextKind::Comment)
            } else {
                (TextKind::Plain, TextKind::Note)
            };
            parts.extend([TextPart::new(" ;", sign), TextPart::new(note, kind)]);
        }
        parts
    }

    /// The comment of the user or of an extension at the row.
    fn comment(&self, row: &CodeRow) -> Option<String> {
        let comment = self.names.comment(row)?;
        let owner = comment.owner.as_ref();
        let owner = owner.map_or_else(String::new, |owner| format!("[{owner}] "));
        Some(format!("{owner}{}", printable(&comment.text)))
    }

    /// The instruction with its operands and keys, and with the complete names
    /// when `whole` is set.
    fn operation(&self, row: &CodeRow, layout: InstructionLayout, whole: bool) -> Vec<TextPart> {
        let names = RowNames::new(
            row,
            &self.names,
            NameView {
                image: self.image,
                symbolic: self.settings.symbolic,
                editing: self.editing,
                file_offsets: self.file_offsets,
                based: self.base.delta() != 0,
                whole,
                readable_names: self.settings.readable_names && !whole,
            },
        );
        let layout = OperandLayout {
            mapped: self.mapped(row),
            wide_address: layout.wide_address,
            compact: layout.compact,
            text_width: layout.text_width,
            branch_indicators: !self.editing,
            resolve_pc_relative: self.settings.symbolic,
            extension_targets: self.editor.wide_contributed_addresses(self.context.mode),
            external_name: row.external_text().is_some() && names.branch.is_some(),
        };
        instruction_parts(
            row,
            layout,
            self.base,
            self.offsets,
            self.operand_label(row),
            &names,
        )
    }
}

/// Add the note about the processor when it fits in `space` cells after the
/// mnemonic column. Never leave a part of a qualification on the screen.
pub fn append_cpu_note(row: &CodeRow, parts: &mut Vec<TextPart>, space: usize) {
    let Some(note) = row.instruction.cpu_note else {
        return;
    };
    let width = parts.iter().map(TextPart::width).sum::<usize>();
    let Some(free) = space.checked_sub(width + 3 + note.comment.len()) else {
        return;
    };
    text::align_arm_operands(row, parts, free);
    parts.extend([
        TextPart::plain(" ; "),
        TextPart::new(note.comment, TextKind::Comment),
    ]);
}

/// The label of a key in the visible `rows` that opens `row`, or `*` when keys
/// with different labels do.
#[must_use]
pub fn incoming_label(rows: &[CodeRow], row: &CodeRow) -> Option<char> {
    let mut labels = rows
        .iter()
        .flat_map(text::key_destinations)
        .filter(|&(address, _)| address == row.instruction.address)
        .map(|(_, label)| label);
    let first = labels.next()?;
    Some(if labels.any(|label| label != first) {
        '*'
    } else {
        first
    })
}
