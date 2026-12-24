//! What the rows of Decode have in common. The view and a printed block
//! (Shift+F4) take the text of their rows from here.

use hiewbie_core::formats::{BinaryFormat, Executable};
use hiewbie_core::instructions::spelling::PROCEDURE_SEPARATOR;
use hiewbie_core::instructions::{AddressOperand, BundleRow, DecodeMode, MAX_INSTRUCTION_BYTES};
use hiewbie_core::{ByteSource, CodeNames, CodeRow, DecodeContext, DisplayBase, Editor};
use ratatui::style::Color;
use ratatui::text::Span;

use super::code_names::{NameView, RowNames};
use super::code_view::{
    CodeOffsets, OpcodeColumn, OperandLabel, OperandLayout, ends_procedure, instruction_spans,
};
use super::hex_view::wide_display_address;
use super::ordinal_names::OrdinalView;
use super::render::dos_style;
use super::{Ui, escaped_text};
use crate::hiew_ini::CodeColors;

/// The settings of the user for the text of a row.
#[derive(Clone, Copy)]
pub(super) struct RowSettings<'a> {
    /// Alt+F11 has not hidden the names.
    pub symbolic: bool,
    pub colors: CodeColors,
    pub ordinals: &'a OrdinalView,
}

/// The room for the text of a row.
#[derive(Clone, Copy)]
pub(super) struct InstructionLayout {
    pub wide_address: bool,
    pub compact: bool,
    /// Cells from the mnemonic column to the edge of the screen. The operands
    /// of a row with a key are cut to them, and the key is not.
    pub text_width: usize,
}

pub(super) struct CodeRows<'a, S: ByteSource> {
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

impl<S: ByteSource> Ui<S> {
    /// Read the names of NE ordinals when the view first needs them.
    pub(super) fn load_ne_ordinals(&mut self) -> Result<(), String> {
        let named = !self.editor.is_editing()
            && !self.editor.shows_file_offsets()
            && self.editor.display_base().delta() == 0
            && !self.editor.decode_context().raw
            && self
                .editor
                .executable()
                .is_some_and(|image| image.format == BinaryFormat::Ne);
        if named {
            self.ne_ordinals.autoload()?;
        }
        Ok(())
    }
}

/// Read the names for `rows`. The rows are ready for [`CodeRows`] after this.
pub(super) fn read_names<S: ByteSource>(
    editor: &mut Editor<S>,
    symbolic: bool,
    rows: &[CodeRow],
) -> CodeNames {
    if !symbolic {
        return CodeNames::default();
    }
    // HIEW 8.63 also names imports beside file offsets, but not in edit.
    if !editor.is_editing() && !editor.decode_context().raw {
        editor.prepare_code_imports(rows);
    }
    editor.code_names(rows)
}

impl<'a, S: ByteSource> CodeRows<'a, S> {
    pub(super) fn new(editor: &'a Editor<S>, settings: RowSettings<'a>, names: CodeNames) -> Self {
        let context = editor.decode_context();
        let editing = editor.is_editing();
        let base = editor.display_base();
        let based = base.delta() != 0;
        let shows_offsets = !editing && editor.shows_file_offsets();
        let image = editor.executable();
        // HIEW 8.63 shows branch destinations at file offsets in Decode edit,
        // like the address column.
        let edit_image = image.filter(|_| editing && !context.raw);
        let offsets = if based && context.raw {
            CodeOffsets::Raw(context.base)
        } else if shows_offsets || based {
            image.map_or(CodeOffsets::Virtual, CodeOffsets::File)
        } else {
            edit_image.map_or(CodeOffsets::Virtual, CodeOffsets::Edit)
        };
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

    /// Whether the row shows a local address.
    pub(super) fn mapped(&self, row: &CodeRow) -> bool {
        row.mapped && self.show_virtual && self.addressed
    }

    /// The number in the address column.
    pub(super) fn address(&self, row: &CodeRow) -> i128 {
        self.base.apply(if self.show_virtual {
            let address = row.instruction.address.get();
            self.editor
                .unit_address(address, row.mapped)
                .unwrap_or(address)
        } else {
            row.offset.get()
        })
    }

    /// Whether the image has addresses of more than 32 bits. The whole image
    /// decides, not the rows in view, so the columns stay in their places while
    /// the user moves.
    pub(super) fn long_image(&self) -> bool {
        self.show_virtual
            && self.addressed
            && self.image.is_some_and(|image| {
                let mut regions = image.regions.iter();
                regions.any(|region| wide_display_address(region.address.get().into()))
            })
    }

    pub(super) fn bundle_row(&self, row: &CodeRow) -> Option<BundleRow> {
        self.editor.bundle_row(row)
    }

    /// The opcode column. It depends on the width of the screen and on the size
    /// of addresses, never on the rows, so it stays in its place while the user
    /// moves. `space` counts the cells of the bytes and the text, and `wanted`
    /// is the width that the user set.
    pub(super) fn opcode_column(
        &self,
        wanted: Option<usize>,
        long_addresses: bool,
        space: usize,
    ) -> OpcodeColumn {
        let mode = self.context.mode;
        let whole = match mode {
            Some(DecodeMode::Contributed(name)) => match self.editor.decoder_setup(name) {
                Some((setup, _)) => usize::from(setup.record),
                None => self
                    .editor
                    .contributed_architectures()
                    .iter()
                    .find(|architecture| architecture.name == name)
                    .map_or(0, |architecture| usize::from(architecture.longest)),
            },
            _ => 0,
        }
        .max(MAX_INSTRUCTION_BYTES);
        let text = match mode {
            // ldr         r12,[000000214] --↓1 ;=00402000 --↓2
            Some(DecodeMode::Arm | DecodeMode::Thumb | DecodeMode::Contributed(_)) => 47,
            // cmp         d,[00000001`40003010],012345678 --↓1
            _ if long_addresses => 48,
            // mov         d,[000402000],000402008 --↓1 --↓2
            _ => 45,
        };
        // Long operands give way to eight bytes at 80 columns, and to fewer
        // bytes on a narrower screen.
        let fixed = (space.saturating_sub(text) / 2)
            .max(space / 7)
            .clamp(1, whole);
        // A width that the user set may leave less room for the text, but a
        // mnemonic and a key always fit.
        let shown = wanted.map_or(fixed, |bytes| {
            bytes.min((space.saturating_sub(12) / 2).max(1))
        });
        OpcodeColumn {
            shown,
            fixed,
            whole,
        }
    }

    /// The name at the address of the row.
    pub(super) fn name(&self, row: &CodeRow) -> Option<String> {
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
            .map(|name| name.text.as_str())
            .or(entry_name)
            .map(escaped_text)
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
                self.settings.ordinals.name(module, ordinal).map_or_else(
                    || format!("{}.{ordinal}", escaped_text(module)),
                    escaped_text,
                ),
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

    /// The instruction with its operands, keys and comment.
    pub(super) fn instruction(
        &self,
        row: &CodeRow,
        layout: InstructionLayout,
    ) -> Vec<Span<'static>> {
        let names = RowNames::new(
            row,
            &self.names,
            NameView {
                symbolic: self.settings.symbolic,
                editing: self.editing,
                file_offsets: self.file_offsets,
                based: self.base.delta() != 0,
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
            external_name: row.external_branch.is_some() && names.branch.is_some(),
        };
        let mut spans = instruction_spans(
            row,
            layout,
            self.base,
            self.settings.colors,
            self.offsets,
            self.operand_label(row),
            &names,
        );
        let comment = self.names.comment(row);
        // HIEW 8.63 writes a comment in place of the separator.
        if comment.is_none()
            && self.context.mode.is_some_and(DecodeMode::is_x86)
            && ends_procedure(&row.instruction, self.context.mode)
        {
            spans.extend([Span::raw(" ; "), Span::raw(PROCEDURE_SEPARATOR)]);
        }
        // The comment follows the keys, and the right edge cuts it.
        if let Some(comment) = comment {
            let owner = comment.owner.as_ref();
            let owner = owner.map_or_else(String::new, |owner| format!("[{owner}] "));
            let note = format!("{owner}{}", escaped_text(&comment.text));
            spans.extend(if let Some(color) = self.settings.colors.comment {
                [Span::raw(" ;"), Span::styled(note, dos_style(color))]
            } else {
                // In 8.63 it continues the white of a character comment.
                let style = spans
                    .last()
                    .map(|span| span.style)
                    .filter(|style| style.fg == Some(Color::White))
                    .unwrap_or_default();
                [Span::styled(" ;", style), Span::styled(note, style)]
            });
        }
        spans
    }
}

/// The rows of a bundle share its address and the bytes at their borders, so a
/// bracket joins them.
pub(super) fn bundle_joint(bundle: Option<BundleRow>) -> &'static str {
    bundle.map_or(" ", |bundle| match (bundle.slot, bundle.last) {
        (0, _) => "┌",
        (_, false) => "│",
        (_, true) => "└",
    })
}
