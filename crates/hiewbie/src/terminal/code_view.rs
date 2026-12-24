use hiewbie_core::instructions::spelling::{
    OperandKind, OperandNames, PROCEDURE_SEPARATOR, X86Spelling, hiew_raw_target,
};

use hiewbie_core::formats::{BinaryFormat, Executable, VirtualAddress};
use hiewbie_core::instructions::{
    AddressOperand, DecodeMode, DecodeStatus, DecodedInstruction, MAX_INSTRUCTION_BYTES,
    OperandRole,
};
use hiewbie_core::symbols::Symbol;
use hiewbie_core::{
    ByteSource, CodeNames, CodeRow, Command, DataPlace, DisplayBase, FileOffset, OffsetView,
    written_address,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::code_names::{NameView, RowNames, operand_name, row_label};
use super::hex_view::{BYTE_BODY, address_digits, display_address, wide_display_address};
use super::render::{MARK, SEARCH_HIT, dos_style, set_body_caret};
use super::{EntryColumn, Ui, UiAction, escaped_text};
use crate::hiew_ini::CodeColors;

const SELECTED_BYTE: Style = Style::new().fg(Color::Blue).bg(Color::Gray);
const MODIFIED_BYTE: Style = BYTE_BODY.fg(Color::LightYellow);
const BRANCH: Style = BYTE_BODY.fg(Color::Yellow);
/// Cells that stay for the text beside the bytes of an instruction longer
/// than any x86 one, in edit, where a row has no keys.
const LONG_ROW_TEXT: usize = 30;
/// Follows the key of a call or a jump through memory that opens the cell with
/// the address in Hex, because the address itself is not known.
const ADDRESS_CELL: &str = "*";

#[derive(Clone, Copy)]
struct InstructionLayout {
    /// The row shows local addresses.
    mapped: bool,
    wide_address: bool,
    compact: bool,
    /// Cells from the mnemonic column to the edge of the screen. The operands
    /// of a row with a key are cut to them, and the key is not.
    text_width: usize,
    /// HIEW 8.63 removes the branch arrows such as `--↓1` while editing.
    branch_indicators: bool,
    /// HIEW 8.63 shows the address and the loaded value of an ARM
    /// PC-relative operand; Alt+F11 Naked keeps the encoded offset.
    resolve_pc_relative: bool,
    /// A branch target of an extension's decoder has the address form of the
    /// x86 and ARM rows. A small address space keeps the plugin's notation.
    extension_targets: bool,
    /// The row shows the name of a destination in another file. It needs no
    /// mark that says so.
    external_name: bool,
}

#[derive(Default)]
pub(super) struct CodeViewport {
    /// The first and the last row on the screen, for Home and End.
    pub ends: Option<(FileOffset, FileOffset)>,
    pub next_top: Option<FileOffset>,
    pub end: u64,
    pub selected_line: usize,
    pub opcode_column: OpcodeColumn,
}

/// The widths of the opcode column in view, in bytes.
#[derive(Clone, Copy)]
pub(super) struct OpcodeColumn {
    shown: usize,
    /// The width when the user did not set one.
    fixed: usize,
    /// All bytes of the longest instruction, and at least 15 as in HIEW.
    whole: usize,
}

impl Default for OpcodeColumn {
    fn default() -> Self {
        Self {
            shown: MAX_INSTRUCTION_BYTES,
            fixed: MAX_INSTRUCTION_BYTES,
            whole: MAX_INSTRUCTION_BYTES,
        }
    }
}

impl<S: ByteSource> Ui<S> {
    /// Ctrl+Left and Ctrl+Right step from the width on the screen and wrap
    /// between zero and all bytes, as in HIEW 8.63.
    pub(super) fn step_opcode_column(&mut self, wider: bool) {
        let column = &mut self.code_viewport.opcode_column;
        column.shown = match (column.shown, wider) {
            (0, false) => column.whole,
            (width, true) if width >= column.whole => 0,
            (width, true) => width + 1,
            (width, false) => width - 1,
        };
        self.code_opcode_bytes = Some(column.shown).filter(|&width| width != column.fixed);
    }

    /// The opcode column in view. It depends on the width of the screen and on
    /// the size of addresses, never on the rows, so it stays in its place while
    /// the user moves. `space` counts the cells of the bytes and the text.
    fn opcode_column(
        &self,
        mode: Option<DecodeMode>,
        long_addresses: bool,
        space: usize,
    ) -> OpcodeColumn {
        let whole = match mode {
            Some(DecodeMode::Contributed(name)) => self
                .editor
                .contributed_architectures()
                .iter()
                .find(|architecture| architecture.name == name)
                .map_or(0, |architecture| usize::from(architecture.longest)),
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
        let shown = self.code_opcode_bytes.map_or(fixed, |bytes| {
            bytes.min((space.saturating_sub(12) / 2).max(1))
        });
        OpcodeColumn {
            shown,
            fixed,
            whole,
        }
    }

    pub(super) fn place_code_context(&mut self, preceding: usize) {
        self.mode_viewports.reference_cursor = None;
        if let Ok(Some(origin)) = self
            .editor
            .code_context_origin(preceding, self.visible_rows)
        {
            self.top = origin.get();
        } else if self.editor.bundle_layout().is_some() {
            self.top = self.editor.bundle_start(self.editor.cursor()).get();
        }
    }

    pub(super) fn move_code_edit_row(&mut self, forward: bool) -> UiAction {
        let cursor = self.editor.cursor();
        let low = self.hex_caret_on_low_digit();
        if let Err(error) = self.commit_pending_overwrite() {
            self.notice(error.to_string());
            return UiAction::Continue;
        }
        self.pointed_low_nibble = low;
        let (rows, _) = match self.decode_code_viewport(cursor) {
            Ok(window) => window,
            Err(error) => {
                self.notice(error.to_string());
                return UiAction::Continue;
            }
        };
        let Some(index) = rows.iter().position(|row| code_row_contains(row, cursor)) else {
            return UiAction::Continue;
        };
        let target = if forward {
            let row = &rows[index];
            let next = row.offset.get() + row.instruction.length as u64;
            (next < self.editor.document().len()).then_some(FileOffset::new(next))
        } else {
            index.checked_sub(1).map(|previous| rows[previous].offset)
        };
        if let Some(target) = target {
            self.dispatch(Command::Goto(target));
            self.pointed_low_nibble = low;
        }
        UiAction::Continue
    }

    pub(super) fn render_code(&mut self, frame: &mut Frame<'_>, body: Rect) {
        self.mouse_map.begin(body);
        let length = self.editor.document().len();
        let eof = self.editor.is_editing() && self.editor.cursor().get() == length;
        if self.reopen_required || (length == 0 && !eof) {
            let text = if self.reopen_required {
                "<file was replaced; exit and reopen before analysis>".into()
            } else {
                let (address, mapped) = self.editor.presentation_address(self.editor.cursor());
                let marker = if mapped { '.' } else { ' ' };
                format!(
                    "{}:",
                    display_address(address, marker, wide_display_address(address))
                )
            };
            frame.render_widget(
                Paragraph::new(text).style(BYTE_BODY),
                Rect::new(body.x + 1, body.y, body.width - 1, 1),
            );
            self.draw_position(frame, body, 0, length);
            return;
        }
        let cursor = self.editor.cursor();
        if cursor.get() < self.top {
            self.top = cursor.get();
        }
        let (rows, end) = match self.decode_code_viewport(cursor) {
            Ok(result) => result,
            Err(error) => {
                self.notice_view_error(format!("Code unavailable; raw bytes: {error}"));
                if cursor.get() - self.top >= self.visible_rows as u64 {
                    self.top = cursor.get();
                }
                self.render_bytes(frame, frame.area());
                return;
            }
        };
        if self.message.starts_with("Code unavailable; raw bytes:") {
            self.hint("Code analysis available");
        }
        let context = self.editor.decode_context();
        let editing = self.editor.is_editing();
        let base = self.editor.display_base();
        let based = base.delta() != 0;
        let file_offsets = !editing && self.editor.shows_file_offsets();
        let show_virtual = !editing && !file_offsets && !based;
        let mapped_names = show_virtual && !context.raw;
        // A format, a raw base or an extension's map gives the addresses.
        let addressed =
            !context.raw || context.base.get() != 0 || self.editor.address_map().is_some();
        if mapped_names
            && self
                .editor
                .executable()
                .is_some_and(|image| image.format == BinaryFormat::Ne)
            && let Err(error) = self.ne_ordinals.autoload()
        {
            self.notice_view_error(error);
        }
        let import_names = self.symbolic_operands && mapped_names;
        // HIEW 8.63 also names imports beside file offsets, but not in edit.
        let import_view = self.symbolic_operands && !editing && !context.raw;
        if import_view {
            self.editor.prepare_code_imports(&rows);
        }
        let names = if self.symbolic_operands {
            self.editor.code_names(&rows)
        } else {
            CodeNames::default()
        };
        let position = |row: &CodeRow| {
            if editing || file_offsets || based {
                row.offset.get()
            } else {
                row.instruction.address.get()
            }
        };
        let image = self.editor.executable();
        let pe64 = image.is_some_and(|image| image.format == BinaryFormat::Pe64);
        // HIEW 8.63 shows branch destinations at file offsets in Decode edit,
        // like the address column.
        let edit_image = image.filter(|_| editing && !context.raw);
        let offsets = if based && context.raw {
            CodeOffsets::Raw(context.base)
        } else if file_offsets || based {
            image.map_or(CodeOffsets::Virtual, CodeOffsets::File)
        } else {
            edit_image.map_or(CodeOffsets::Virtual, CodeOffsets::Edit)
        };
        let compact_pe64 = pe64 && !context.raw && body.width < 89;
        // The whole image decides, not the rows in view, so the columns stay in
        // their places while the user moves.
        let wide_image = show_virtual
            && addressed
            && image.is_some_and(|image| {
                let mut regions = image.regions.iter();
                regions.any(|region| wide_display_address(region.address.get().into()))
            });
        let wide = length.saturating_sub(1) > u64::from(u32::MAX)
            || (pe64 && !compact_pe64)
            || (wide_image && !compact_pe64)
            || ((!compact_pe64 || based)
                && rows
                    .iter()
                    .any(|row| wide_display_address(base.apply(position(row)))));
        let wide_row = wide && body.width >= 36;
        let op_column = if wide_row { 21 } else { 12 };
        // One cell between the opcode and mnemonic holds the incoming label.
        let screen = usize::from(body.width);
        let space = screen.saturating_sub(op_column + 1);
        let compact = body.width < 63;
        let long_addresses = wide || (pe64 && !context.raw);
        let column = self.opcode_column(context.mode, long_addresses, space);
        let opcode_bytes = if !editing {
            column.shown
        } else if compact {
            MAX_INSTRUCTION_BYTES.min((space.saturating_sub(12) / 2).max(1))
        } else {
            // A row has no keys in edit, so HIEW's 15 bytes fit. A longer
            // instruction gets its bytes as far as the text leaves room.
            let room = space.saturating_sub(LONG_ROW_TEXT) / 2;
            column.whole.min(room).max(MAX_INSTRUCTION_BYTES)
        };
        let follows_byte = editing || self.code_opcode_bytes != Some(opcode_bytes);
        let mnemonic_column = op_column + 2 * opcode_bytes + 1;
        let layout = InstructionLayout {
            mapped: false,
            wide_address: wide,
            compact,
            text_width: screen.saturating_sub(mnemonic_column),
            branch_indicators: !editing,
            resolve_pc_relative: self.symbolic_operands,
            extension_targets: self.editor.wide_contributed_addresses(context.mode),
            external_name: false,
        };
        let name_view = NameView {
            symbolic: self.symbolic_operands,
            editing,
            file_offsets: file_offsets || based,
            based,
        };
        // Format operands once, including resolved names, before placing bytes.
        let mut instructions = Vec::with_capacity(rows.len());
        for row in &rows {
            let mapped = row.mapped && show_virtual && addressed;
            let import = if import_view
                && row.mapped
                && row.mode.is_some_and(DecodeMode::is_x86)
                && (show_virtual || !row.instruction.x86_rip_relative)
            {
                match row.operand {
                    Some(
                        AddressOperand::Memory(address)
                        | AddressOperand::Indirect { slot: address, .. },
                    ) => self.editor.code_import_name(address),
                    _ => None,
                }
            } else {
                None
            };
            let ne_label = if mapped_names && mapped {
                image
                    .and_then(|image| row.ne_ordinal_import(image))
                    .map(|(module, ordinal)| {
                        self.ne_ordinals.name(module, ordinal).map_or_else(
                            || format!("{}.{ordinal}", escaped_text(module)),
                            escaped_text,
                        )
                    })
            } else {
                None
            };
            // CodeRow.operand is reserved for file-backed targets. An
            // encoded address can also name a virtual-only location.
            let virtual_name = if import_names && mapped {
                row.instruction
                    .address_operand
                    .map(AddressOperand::address)
                    .or_else(|| row.instruction.direct_branch.map(|target| target.address))
                    .and_then(|address| self.editor.virtual_name(address))
            } else {
                None
            };
            let operand_label = ne_label
                .map(OperandLabel::Ne)
                .or_else(|| import.map(OperandLabel::Pe))
                .or_else(|| virtual_name.map(OperandLabel::Virtual));
            let row_names = RowNames::new(row, &names, name_view);
            let layout = InstructionLayout {
                mapped,
                external_name: row.external_branch.is_some() && row_names.branch.is_some(),
                ..layout
            };
            let mut instruction = instruction_spans(
                row,
                layout,
                base,
                self.code_colors,
                offsets,
                operand_label,
                &row_names,
            );
            let comment = names.comment(row);
            // HIEW 8.63 writes a comment in place of the separator.
            if comment.is_none()
                && context.mode.is_some_and(DecodeMode::is_x86)
                && ends_procedure(&row.instruction, context.mode)
            {
                instruction.extend([Span::raw(" ; "), Span::raw(PROCEDURE_SEPARATOR)]);
            }
            let mut width = instruction.iter().map(Span::width).sum::<usize>();
            // The comment follows the keys, and the right edge cuts it.
            if let Some(comment) = comment {
                let owner = comment.owner.as_ref();
                let owner = owner.map_or_else(String::new, |owner| format!("[{owner}] "));
                let note = format!("{owner}{}", escaped_text(&comment.text));
                let note = if let Some(color) = self.code_colors.comment {
                    [Span::raw(" ;"), Span::styled(note, dos_style(color))]
                } else {
                    // In 8.63 it continues the white of a character comment.
                    let style = instruction
                        .last()
                        .map(|span| span.style)
                        .filter(|style| style.fg == Some(Color::White))
                        .unwrap_or_default();
                    [Span::styled(" ;", style), Span::styled(note, style)]
                };
                width += note.iter().map(Span::width).sum::<usize>();
                instruction.extend(note);
            }
            instructions.push((row, mapped, instruction, width));
        }
        let block = self
            .editor
            .block_selection()
            .map(|selection| selection.range);
        let search_match = self.view_search_match();
        let mut lines = Vec::with_capacity(rows.len());
        let mut caret = None;
        for (row_index, (row, mapped, mut instruction, width)) in
            instructions.into_iter().enumerate()
        {
            self.mouse_map.add_instruction(row.offset);
            let offset = row.offset.get();
            let marker = if mapped { '.' } else { ' ' };
            // HIEW 8.63 names LE and LX entries only beside local addresses,
            // and NE entries in every view. Its NE row also shows the byte
            // after the name, which the owner chose to omit (NE-02).
            let entry_name = image
                .filter(|_| self.symbolic_operands && !context.raw)
                .and_then(|image| {
                    image
                        .linear_export_name_at(row.offset)
                        .filter(|_| mapped)
                        .or_else(|| image.ne_export_name_at(row.offset))
                });
            let name = names
                .at_row(row)
                .map(|name| name.text.as_str())
                .or(entry_name)
                .map(escaped_text);
            // One blank cell follows the name and its colon. A longer name
            // covers the opcode bytes, except where they are needed.
            let field = op_column - 2;
            let covers_bytes = name.as_ref().is_some_and(|name| {
                Span::raw(name.as_str()).width() >= field
                    && !editing
                    && opcode_bytes != 0
                    && !code_row_contains(row, cursor)
            });
            // The rows of a bundle share its address and the bytes at their
            // borders, so a bracket joins them.
            let bundle = self.editor.bundle_row(row);
            let joint = bundle.map_or(" ", |bundle| match (bundle.slot, bundle.last) {
                (0, _) => "┌",
                (_, false) => "│",
                (_, true) => "└",
            });
            let mut spans = if let Some(name) = name {
                let cells = if covers_bytes {
                    mnemonic_column - 2
                } else {
                    field
                };
                let (shown, end) = row_label(&name, cells);
                let shown = shown.to_owned();
                let used = 1 + Span::raw(shown.as_str()).width() + 1;
                let column = if covers_bytes {
                    mnemonic_column - 1
                } else {
                    op_column
                };
                // A name over the bytes ends where the incoming label starts.
                let joint = if covers_bytes { "" } else { joint };
                let gap = column.saturating_sub(used + joint.chars().count());
                let gap = " ".repeat(gap);
                vec![
                    Span::raw(" "),
                    Span::styled(shown, dos_style(self.code_colors.name)),
                    Span::raw(format!("{end}{gap}{joint}")),
                ]
            } else {
                let value = base.apply(position(row));
                let address = if wide && !wide_row && wide_display_address(value) {
                    if let Ok(magnitude) = u64::try_from(value.unsigned_abs()) {
                        format!("…{:08X}", magnitude as u32)
                    } else {
                        display_address(value, marker, false)
                    }
                } else {
                    display_address(value, marker, wide_row)
                };
                let address = match bundle {
                    Some(bundle) if bundle.slot > 0 => " ".repeat(Span::raw(address).width()),
                    _ => address,
                };
                vec![Span::raw(format!(" {address}:{joint}"))]
            };
            let window = if covers_bytes {
                ByteWindow::default()
            } else {
                // A width that the user set shows the first bytes, as in HIEW.
                let selected = (follows_byte && code_row_contains(row, cursor))
                    .then(|| (cursor.get() - offset) as usize);
                ByteWindow::new(row.instruction.length, opcode_bytes, selected)
            };
            if window.cut_start {
                spans.push(Span::raw(" …"));
            }
            let first_byte = op_column + 2 * usize::from(window.cut_start);
            let shown_bytes = &row.instruction.bytes()[window.start..window.end];
            for (column_index, byte) in shown_bytes.iter().copied().enumerate() {
                let byte_index = window.start + column_index;
                let position = FileOffset::new(offset + byte_index as u64);
                let current = cursor == position;
                let pending = self.pending_nibble.filter(|_| current);
                let shown = pending.map_or(byte, |digit| (digit << 4) | (byte & 15));
                let style =
                    if !editing && search_match.is_some_and(|range| range.contains(position)) {
                        SEARCH_HIT
                    } else if current && !editing {
                        SELECTED_BYTE
                    } else if block.is_some_and(|range| range.contains(position)) {
                        MARK
                    } else if editing
                        && (shown != byte || self.editor.document().is_byte_modified(position))
                    {
                        MODIFIED_BYTE
                    } else {
                        BYTE_BODY
                    };
                let style = if style == BYTE_BODY {
                    super::annotations::byte_mark_style(&self.editor, style, position)
                } else {
                    style
                };
                spans.push(Span::styled(format!("{shown:02X}"), style));
                let column = first_byte + 2 * column_index;
                self.mouse_map.add(
                    row_index,
                    column..column + 2,
                    position,
                    Some(EntryColumn::Hex),
                );
                if current && self.editing_caret_visible() {
                    let nibble = usize::from(
                        self.entry_column == EntryColumn::Hex && self.hex_caret_on_low_digit(),
                    );
                    caret = Some((column + nibble, row_index));
                }
            }
            if covers_bytes {
                self.mouse_map
                    .add(row_index, op_column..mnemonic_column, row.offset, None);
            } else {
                if window.cut_end {
                    spans.push(Span::raw("… "));
                }
                spans.push(Span::raw(" ".repeat(2 * (opcode_bytes - window.cells()))));
            }
            let mut labels = rows
                .iter()
                .filter(|_| !editing)
                .flat_map(key_destinations)
                .filter(|&(address, _)| address == row.instruction.address)
                .map(|(_, label)| label);
            let incoming = labels.next().map(|first| {
                if labels.any(|label| label != first) {
                    '*'
                } else {
                    first
                }
            });
            spans.push(incoming.map_or_else(
                || Span::raw(" "),
                |label| Span::styled(label.to_string(), BRANCH),
            ));
            // Keep operand labels, immediate comments and navigation ahead of
            // optional CPU notes. Never leave a partial qualification on screen.
            let mut end = mnemonic_column + width;
            if let Some(note) = row.instruction.cpu_note
                && end + 3 + note.comment.len() <= usize::from(body.width)
            {
                let free = usize::from(body.width) - (end + 3 + note.comment.len());
                end += align_arm_operands(row, &mut instruction, free);
                instruction.push(Span::raw(" ; "));
                let style = self
                    .code_colors
                    .comment
                    .map_or(BYTE_BODY.fg(Color::White), dos_style);
                instruction.push(Span::styled(note.comment, style));
                end += 3 + note.comment.len();
            }
            self.mouse_map
                .add(row_index, mnemonic_column..end, row.offset, None);
            spans.extend(instruction);
            lines.push(Line::from(spans));
        }
        if eof {
            let address = display_address(base.apply(length), ' ', wide_row);
            lines.push(Line::from(format!(" {address}: ")));
            if self.editing_caret_visible() {
                caret = Some((
                    op_column + usize::from(self.hex_caret_on_low_digit()),
                    rows.len(),
                ));
            }
        }
        if let Some((x, y)) = caret {
            set_body_caret(frame, body, x, y);
        }
        self.code_viewport = CodeViewport {
            ends: rows
                .first()
                .zip(rows.last())
                .map(|(first, last)| (first.offset, last.offset)),
            next_top: rows.get(1).map(|row| row.offset),
            end,
            opcode_column: column,
            selected_line: rows
                .iter()
                .position(|row| code_row_contains(row, cursor))
                .unwrap_or(if eof { rows.len() } else { 0 }),
        };
        frame.render_widget(Paragraph::new(lines).style(BYTE_BODY), body);
        // Like Hex and Text, Decode fills the bar from the top through the
        // last byte of a 16-byte window after the displayed rows.
        self.draw_position(frame, body, end.saturating_add(15), length);
    }

    fn decode_code_viewport(
        &mut self,
        cursor: FileOffset,
    ) -> Result<(Vec<CodeRow>, u64), hiewbie_core::Error> {
        self.editor.set_immediate_keys(self.symbolic_operands);
        // Code can open at any byte of Hex, and only a bundle can be decoded.
        let top = FileOffset::new(self.top);
        self.top = self.editor.bundle_row_start(top).get();
        let mut rows = self
            .editor
            .code_viewport(FileOffset::new(self.top), self.visible_rows)?;
        let mut end = code_window_end(&rows);
        let eof = self.editor.is_editing() && cursor.get() == self.editor.document().len();
        if eof && end == cursor.get() {
            if rows.len() == self.visible_rows && !rows.is_empty() {
                rows.remove(0);
                self.top = rows.first().map_or(end, |row| row.offset.get());
            }
        } else if self.top != cursor.get() && cursor.get() >= end {
            // The whole bundle of the instruction is on the screen.
            let top = self.editor.bundle_start(cursor);
            self.top = top.get();
            rows = self.editor.code_viewport(top, self.visible_rows)?;
            end = code_window_end(&rows);
        }
        Ok((rows, end))
    }
}

/// The bytes of an instruction that its opcode column shows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct ByteWindow {
    start: usize,
    end: usize,
    /// A mark in the place of one byte tells that there are more. A column of
    /// one or two bytes has no room for it.
    cut_start: bool,
    cut_end: bool,
}

impl ByteWindow {
    /// The first bytes of `length`, or the ones around the selected byte.
    fn new(length: usize, column: usize, selected: Option<usize>) -> Self {
        let selected = selected.unwrap_or(0);
        if length <= column || column < 3 {
            let start = (selected + 1).saturating_sub(column).min(length);
            let end = (start + column).min(length);
            return Self {
                start,
                end,
                ..Self::default()
            };
        }
        if selected < column - 1 {
            return Self {
                end: column - 1,
                cut_end: true,
                ..Self::default()
            };
        }
        let last = length - (column - 1);
        if selected > last {
            return Self {
                start: last,
                end: length,
                cut_start: true,
                cut_end: false,
            };
        }
        Self {
            start: selected + 3 - column,
            end: selected + 1,
            cut_start: true,
            cut_end: true,
        }
    }

    /// The bytes of room that the window takes, with its marks.
    fn cells(self) -> usize {
        self.end - self.start + usize::from(self.cut_start) + usize::from(self.cut_end)
    }
}

fn code_row_contains(row: &CodeRow, offset: FileOffset) -> bool {
    let start = row.offset.get();
    (start..start + row.instruction.length as u64).contains(&offset.get())
}

fn code_window_end(rows: &[CodeRow]) -> u64 {
    rows.last()
        .map_or(0, |row| row.offset.get() + row.instruction.length as u64)
}

/// The addresses that a row's keys lead to, each with its key.
fn key_destinations(row: &CodeRow) -> impl Iterator<Item = (VirtualAddress, char)> {
    let main = row.branch_label.and_then(|label| {
        let address = if let Some(target) = row.branch_target() {
            target.address
        } else {
            match row.operand? {
                // An x86 key follows the pointer; an ARM key opens the slot.
                AddressOperand::Indirect { .. } if !is_arm(row.mode) => row.indirect_target?,
                operand => operand.address(),
            }
        };
        Some((address, label))
    });
    let pointer = row
        .pointer
        .and_then(|pointer| Some((pointer.target.address, pointer.label?)));
    main.into_iter().chain(pointer)
}

#[derive(Clone, Copy)]
enum CodeOffsets<'a> {
    Virtual,
    File(&'a Executable),
    Edit(&'a Executable),
    Raw(VirtualAddress),
}

impl<'a> CodeOffsets<'a> {
    fn view(self) -> Option<OffsetView<'a>> {
        match self {
            Self::Virtual => None,
            Self::File(image) | Self::Edit(image) => Some(OffsetView::Image(image)),
            Self::Raw(base) => Some(OffsetView::Raw(base)),
        }
    }

    fn branch_offset(self, row: &CodeRow, address: VirtualAddress) -> Option<FileOffset> {
        match self {
            Self::Virtual => None,
            Self::File(image) if row.mapped => image.file_view_offset(address).ok(),
            Self::Edit(image) if row.mapped => image.va_to_file(address).ok(),
            Self::File(_) | Self::Edit(_) => Some(FileOffset::new(address.get())),
            Self::Raw(base) => address.get().checked_sub(base.get()).map(FileOffset::new),
        }
    }
}

enum OperandLabel<'a> {
    Pe(&'a Symbol),
    Ne(String),
    Virtual(&'a str),
}

fn instruction_spans(
    row: &CodeRow,
    layout: InstructionLayout,
    base: DisplayBase,
    colors: CodeColors,
    offsets: CodeOffsets<'_>,
    operand_label: Option<OperandLabel<'_>>,
    names: &RowNames,
) -> Vec<Span<'static>> {
    let mapped = layout.mapped;
    let mode = row.mode;
    let instruction = &row.instruction;
    let invalid_with_operands = instruction.status == DecodeStatus::InvalidEncoding
        && (instruction.text.starts_with("lock ") || instruction.text.starts_with("#3D "));
    let special_register_move = mode.is_some_and(DecodeMode::is_x86)
        && matches!(
            instruction.status,
            DecodeStatus::InvalidEncoding | DecodeStatus::InvalidForMode
        )
        && instruction.text.starts_with("mov ");
    if instruction.status != DecodeStatus::Decoded
        && !invalid_with_operands
        && !special_register_move
    {
        // The text of a rejected row starts with its mark, such as `#UD`.
        let state = match instruction.status {
            DecodeStatus::Unsupported => "unsupported: ",
            _ => "",
        };
        let mut spans = vec![Span::raw(format!(
            "{state}{}",
            escaped_text(&instruction.text)
        ))];
        append_delay_slot(&mut spans, instruction, colors);
        return spans;
    }
    let virtual_label = |name| format!("[virtual] {}", escaped_text(name));
    if !mode.is_some_and(DecodeMode::is_x86) {
        let mut spans = Vec::new();
        let mut loaded = None;
        if row.thumb_it_unknown {
            spans.push(Span::styled("IT? ", MODIFIED_BYTE));
        }
        if is_arm(mode) {
            let (text, value) = arm_spans(row, layout, base, colors, offsets, names);
            spans.extend(text);
            loaded = value;
        } else if !instruction.operand_spans.is_empty() {
            spans.extend(extension_spans(row, layout, base, colors, offsets, names));
        } else {
            let text = offsets
                .view()
                .map_or(instruction.text.as_str().into(), |view| {
                    row.file_offset_operands(view, base)
                });
            spans.push(Span::raw(escaped_text(&text)));
            loaded = row
                .loaded_value
                .filter(|_| layout.resolve_pc_relative)
                .map(super::arm_listing::loaded_text);
        }
        if let Some(OperandLabel::Virtual(name)) = operand_label {
            spans.push(Span::raw(" ; "));
            spans.push(Span::styled(virtual_label(name), dos_style(colors.name)));
        }
        append_keys(&mut spans, row, loaded, layout);
        append_delay_slot(&mut spans, instruction, colors);
        return spans;
    }
    let spelling = X86Spelling::new(instruction, mode);
    let name = spelling.name;
    let lock = spelling.lock;
    let label = match operand_label {
        Some(OperandLabel::Ne(label)) => {
            let name = match name {
                "call" => "callf",
                "jmp" => "jmpf",
                _ => name,
            };
            let width = if layout.compact { name.len() + 1 } else { 13 };
            return vec![
                Span::styled(format!("{name:<width$}"), BYTE_BODY),
                Span::styled(label, dos_style(colors.name)),
            ];
        }
        Some(OperandLabel::Pe(symbol)) => Some(import_label(symbol)),
        Some(OperandLabel::Virtual(name)) => Some(virtual_label(name)),
        None => None,
    };
    if let Some(repeated) = spelling.repeated {
        return vec![Span::raw(repeated)];
    }
    let returns = spelling.ends_procedure();
    let mnemonic_style = if returns {
        BYTE_BODY.fg(Color::Cyan)
    } else {
        BYTE_BODY
    };
    // A destination without file bytes has no `.` before its number. One with
    // a virtual address has it, even when the row itself has none.
    let virtual_target = row
        .branch_virtual_address
        .filter(|_| matches!(offsets, CodeOffsets::Virtual));
    let dotted = mapped && !row.branch_outside_file || virtual_target.is_some();
    let mut spans = vec![Span::styled(
        if !spelling.has_operands() {
            format!("{lock}{name}")
        } else if layout.compact || instruction.cpu_note.is_some() {
            format!("{lock}{name} ")
        } else if dotted
            && instruction.direct_branch.is_some()
            && names.branch.is_none()
            && ne_far_target(instruction, offsets).is_none()
        {
            format!("{name:<12}")
        } else {
            let width = (13 - lock.len()).max(name.len() + 1);
            format!("{lock}{name:<width$}")
        },
        mnemonic_style,
    )];
    if instruction.direct_branch.is_some()
        && let Some(label) = names.branch.as_ref().or(label.as_ref())
    {
        spans.extend(operand_name(label, dos_style(colors.name), BYTE_BODY));
    } else if let Some((segment, offset)) = ne_far_target(instruction, offsets) {
        let number = dos_style(colors.number);
        spans.extend([
            Span::styled(format!("0{segment:02X}"), number),
            Span::raw(":"),
            Span::styled(format!("0{offset:04X}"), number),
        ]);
    } else if let Some(target) = instruction.direct_branch.as_ref() {
        let file_target = offsets.branch_offset(row, target.address);
        let value = file_target.map_or_else(
            || {
                if let Some(address) = virtual_target {
                    i128::from(address.get())
                } else if row.branch_outside_file && !mapped && row.mapped {
                    i128::from(hiew_raw_target(instruction, mode, target.address.get()))
                } else {
                    i128::from(target.address.get())
                }
            },
            |offset| base.apply(offset.get()),
        );
        let wide = (layout.wide_address && file_target.is_none()) || wide_display_address(value);
        let address = match u32::try_from(value) {
            // HIEW 8.63 writes a mapped 32-bit target with nine digits after
            // the dot, `.000401030`, like the nine digits of a raw target.
            Ok(address) if dotted && !wide => format!(".{address:09X}"),
            // A wide one without file bytes has nothing in the dot's place.
            _ if (mapped || !row.mapped)
                && !dotted
                && wide
                && value >= 0
                && file_target.is_none() =>
            {
                address_digits(target.address.get(), true)
            }
            _ => display_address(
                value,
                if dotted || (matches!(offsets, CodeOffsets::File(_)) && file_target.is_none()) {
                    '.'
                } else {
                    '0'
                },
                wide,
            ),
        };
        spans.push(Span::styled(address, dos_style(colors.number)));
    } else {
        // Edit has no keys, so the character comment stays.
        let literal = match row.operand {
            _ if !layout.branch_indicators => None,
            Some(AddressOperand::Literal(address)) => Some(address.get()),
            _ => row.pointer.map(|pointer| pointer.target.address.get()),
        };
        let address = data_text(row, base, offsets);
        let operand_names = OperandNames {
            slot: label.as_deref(),
            memory: names.memory.as_deref(),
            address: address.as_deref(),
            immediate: names.immediate.as_deref(),
            literal,
        };
        spelling.write_operands(operand_names, |kind, value| {
            if kind == OperandKind::Name {
                let bracket = spans.last().is_some_and(|span| span.content.ends_with('['));
                let rest = if bracket {
                    dos_style(colors.memory)
                } else {
                    BYTE_BODY
                };
                spans.extend(operand_name(value, dos_style(colors.name), rest));
                return;
            }
            let style = match kind {
                OperandKind::Comment => {
                    // In 8.63 returns have plain operands, including comments.
                    let default = if returns {
                        BYTE_BODY
                    } else {
                        BYTE_BODY.fg(Color::White)
                    };
                    colors.comment.map_or(default, dos_style)
                }
                _ if returns => BYTE_BODY,
                OperandKind::Punctuation => Style::default(),
                OperandKind::Text => BYTE_BODY,
                OperandKind::Register => BYTE_BODY.fg(Color::Reset),
                OperandKind::Number => dos_style(colors.number),
                OperandKind::Name => unreachable!(),
                OperandKind::Memory => dos_style(colors.memory),
            };
            let value = match kind {
                OperandKind::Text | OperandKind::Register => escaped_text(value),
                _ => value.to_owned(),
            };
            spans.push(Span::styled(value, style));
        });
    }
    append_keys(&mut spans, row, None, layout);
    spans
}

/// The segment number and offset of a far NE branch that a fixup resolves.
/// HIEW 8.63 writes them in place of the packed address.
fn ne_far_target(instruction: &DecodedInstruction, offsets: CodeOffsets<'_>) -> Option<(u64, u64)> {
    instruction.x86_far_branch?;
    let target = instruction.direct_branch?.address.get();
    matches!(offsets, CodeOffsets::Virtual).then_some((target >> 16, target & 0xffff))
}

/// Whether a decoded x86 row ends a procedure.
fn ends_procedure(instruction: &DecodedInstruction, mode: Option<DecodeMode>) -> bool {
    instruction.status == DecodeStatus::Decoded
        && X86Spelling::new(instruction, mode).ends_procedure()
}

fn import_label(symbol: &Symbol) -> String {
    if let (Some(ordinal), Some(library)) = (symbol.ordinal, &symbol.library) {
        let stem = library
            .rsplit_once('.')
            .filter(|(_, suffix)| suffix.eq_ignore_ascii_case("dll"))
            .map_or(library.as_str(), |(stem, _)| stem);
        format!("{}.{ordinal}", escaped_text(stem))
    } else {
        escaped_text(&symbol.name)
    }
}

/// An A32 or Thumb row in HIEW's spelling. A direct branch target shows a
/// zero and eight digits, after `.` when mapped, whatever its value.
fn is_arm(mode: Option<DecodeMode>) -> bool {
    matches!(mode, Some(DecodeMode::Arm | DecodeMode::Thumb))
}

/// Put a name in place of the address `shown`, which stands alone or between
/// the brackets of a memory operand.
fn name_part(parts: &mut Vec<(String, super::arm_listing::Part)>, shown: &str, name: &str) {
    use super::arm_listing::Part;

    let bracketed = format!("[{shown}]");
    let Some(index) = parts
        .iter()
        .position(|(text, _)| text == shown || *text == bracketed)
    else {
        return;
    };
    // HIEW gives a name the color that it also uses for status registers.
    let name = (name.to_owned(), Part::Status);
    if parts[index].0 == bracketed {
        parts.splice(
            index..=index,
            [
                ("[".to_owned(), Part::Memory),
                name,
                ("]".to_owned(), Part::Memory),
            ],
        );
    } else {
        parts[index] = name;
    }
}

/// The destination of a branch in the current view. A mapped row has HIEW's `.`
/// prefix.
fn shown_target(
    row: &CodeRow,
    layout: InstructionLayout,
    base: DisplayBase,
    offsets: CodeOffsets<'_>,
    address: VirtualAddress,
) -> String {
    let virtual_target = row
        .branch_virtual_address
        .filter(|_| matches!(offsets, CodeOffsets::Virtual));
    let file_target = offsets.branch_offset(row, address);
    let value = file_target.map_or_else(
        || i128::from(virtual_target.unwrap_or(address).get()),
        |offset| base.apply(offset.get()),
    );
    let outside = matches!(offsets, CodeOffsets::File(_)) && file_target.is_none();
    let marker = if layout.mapped || virtual_target.is_some() || outside {
        "."
    } else {
        ""
    };
    u32::try_from(value).map_or_else(
        |_| display_address(value, '.', true),
        |value| format!("{marker}0{value:08X}"),
    )
}

/// An address in HIEW's form for a memory operand.
fn operand_number(value: i128) -> String {
    if value >= 0 && wide_display_address(value) {
        return address_digits(value as u64, true);
    }
    display_address(value, '0', wide_display_address(value))
}

/// The place of an address in the form of a memory operand.
fn place_text(place: DataPlace, base: DisplayBase) -> String {
    match place {
        DataPlace::File(offset) => operand_number(base.apply(offset.get())),
        // The short high word leaves the end of the row on the screen in Edit.
        DataPlace::NotStored(address) => match (address.get() >> 32, address.get() as u32) {
            (0, low) => format!("VA 0{low:08X}"),
            (high, low) => format!("VA {high:X}`{low:08X}"),
        },
    }
}

/// What a memory operand shows between its brackets when the address column has
/// file offsets, and `None` when it keeps its virtual address. HIEW 8.63 adds
/// the displacement of a RIP operand to the file offset of the instruction.
fn data_text(row: &CodeRow, base: DisplayBase, offsets: CodeOffsets<'_>) -> Option<String> {
    Some(place_text(row.data_place(offsets.view()?)?, base))
}

/// A row of an extension's decoder in the columns and colors of an ARM row.
/// The text and its parts come from the plugin; the host checked that the
/// parts are in order and inside the text.
fn extension_spans(
    row: &CodeRow,
    layout: InstructionLayout,
    base: DisplayBase,
    colors: CodeColors,
    offsets: CodeOffsets<'_>,
    names: &RowNames,
) -> Vec<Span<'static>> {
    use super::arm_listing::MNEMONIC_WIDTH;

    let instruction = &row.instruction;
    let characters: Vec<char> = instruction.text.chars().collect();
    let part = |start: usize, end: usize| -> String {
        characters
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .collect()
    };
    let target = instruction
        .direct_branch
        .filter(|_| layout.extension_targets)
        .map(|target| target.address);
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut mnemonic = None;
    let mut done = 0;
    let mut hangs = false;
    for span in &instruction.operand_spans {
        let gap = part(done, span.start);
        // The column replaces the space after the mnemonic.
        let gap = if spans.is_empty() && mnemonic.is_some() {
            gap.trim_start_matches(' ')
        } else {
            gap.as_str()
        };
        if !gap.is_empty() {
            spans.push(Span::raw(escaped_text(gap)));
        }
        let text = part(span.start, span.end);
        done = span.end;
        match span.role {
            OperandRole::Mnemonic if span.start == 0 => mnemonic = Some(escaped_text(&text)),
            OperandRole::Mnemonic => spans.push(Span::raw(escaped_text(&text))),
            OperandRole::Register => spans.push(Span::styled(
                escaped_text(&text),
                BYTE_BODY.fg(Color::Reset),
            )),
            OperandRole::Address
                if target.is_some_and(|target| written_address(&text) == Some(target.get())) =>
            {
                if let Some(name) = &names.branch {
                    spans.extend(operand_name(name, dos_style(colors.name), BYTE_BODY));
                } else if let Some(target) = target {
                    let shown = shown_target(row, layout, base, offsets, target);
                    // HIEW aligns the digits, so the dot is in the gap.
                    hangs |= spans.is_empty() && shown.starts_with('.');
                    spans.push(Span::styled(shown, dos_style(colors.number)));
                }
            }
            OperandRole::Address if layout.extension_targets => {
                let place = offsets
                    .view()
                    .zip(written_address(&text))
                    .map(|(view, address)| row.address_place(view, VirtualAddress::new(address)));
                let shown =
                    place.map_or_else(|| escaped_text(&text), |place| place_text(place, base));
                spans.push(Span::styled(shown, dos_style(colors.number)));
            }
            OperandRole::Immediate | OperandRole::Address => {
                spans.push(Span::styled(escaped_text(&text), dos_style(colors.number)));
            }
        }
    }
    let rest = part(done, characters.len());
    let rest = if spans.is_empty() && mnemonic.is_some() {
        rest.trim_start_matches(' ')
    } else {
        rest.as_str()
    };
    if !rest.is_empty() {
        spans.push(Span::raw(escaped_text(rest)));
    }
    if let Some(mnemonic) = mnemonic {
        let column = if spans.is_empty() {
            mnemonic
        } else if layout.compact || instruction.cpu_note.is_some() {
            format!("{mnemonic} ")
        } else {
            let width = (MNEMONIC_WIDTH - usize::from(hangs)).max(mnemonic.len() + 1);
            format!("{mnemonic:<width$}")
        };
        spans.insert(0, Span::raw(column));
    }
    spans
}

/// A row with a CPU note is written without columns, so that the note fits.
/// Move its operands back to HIEW's column where `free` cells allow it.
fn align_arm_operands(row: &CodeRow, spans: &mut [Span<'static>], free: usize) -> usize {
    let mnemonic = spans.get_mut(usize::from(row.thumb_it_unknown));
    let Some(mnemonic) = mnemonic.filter(|span| span.content.ends_with(' ')) else {
        return 0;
    };
    let missing = super::arm_listing::MNEMONIC_WIDTH.saturating_sub(mnemonic.width());
    if !is_arm(row.mode) || row.instruction.direct_branch.is_some() || missing > free {
        return 0;
    }
    mnemonic.content = format!("{}{}", mnemonic.content, " ".repeat(missing)).into();
    missing
}

/// The instruction, and the value that a literal load reads.
fn arm_spans(
    row: &CodeRow,
    layout: InstructionLayout,
    base: DisplayBase,
    colors: CodeColors,
    offsets: CodeOffsets<'_>,
    names: &RowNames,
) -> (Vec<Span<'static>>, Option<String>) {
    use super::arm_listing::{
        MNEMONIC_WIDTH, Part, encoded_pc_relative, listing, resolve_pc_relative,
    };

    let instruction = &row.instruction;
    let shown_data = |operand: AddressOperand| {
        data_text(row, base, offsets)
            .unwrap_or_else(|| operand_number(i128::from(operand.address().get())))
    };
    let target = instruction.direct_branch.as_ref().map(|target| {
        let shown = shown_target(row, layout, base, offsets, target.address);
        (target.address.get(), shown)
    });
    let mut row_listing = listing(
        &instruction.text,
        row.mode == Some(DecodeMode::Thumb),
        target
            .as_ref()
            .map(|(address, shown)| (*address, shown.as_str())),
    );
    let mut loaded = None;
    match instruction.address_operand {
        Some(operand) if layout.resolve_pc_relative => {
            let shown = shown_data(operand);
            loaded = resolve_pc_relative(&mut row_listing, operand, &shown, row.loaded_value);
        }
        operand => encoded_pc_relative(
            &mut row_listing,
            row.mode == Some(DecodeMode::Thumb),
            instruction.length,
            instruction.address.get(),
            match operand {
                Some(AddressOperand::Literal(address)) => Some(address.get()),
                _ => None,
            },
        ),
    }
    if let Some(name) = &names.branch
        && let Some((_, shown)) = &target
    {
        name_part(&mut row_listing.parts, shown, name);
        row_listing.hangs = false;
    }
    if let Some(operand) = instruction.address_operand
        && let Some(name) = names.memory.as_ref().or(names.immediate.as_ref())
    {
        let shown = shown_data(operand);
        name_part(&mut row_listing.parts, &shown, name);
    }
    let mnemonic = escaped_text(&row_listing.mnemonic);
    let mut spans = vec![Span::raw(if row_listing.parts.is_empty() {
        mnemonic
    } else if layout.compact || instruction.cpu_note.is_some() {
        format!("{mnemonic} ")
    } else {
        let width = MNEMONIC_WIDTH - usize::from(row_listing.hangs);
        let width = width.max(mnemonic.len() + 1);
        format!("{mnemonic:<width$}")
    })];
    for (text, part) in row_listing.parts {
        let text = escaped_text(&text);
        spans.push(match part {
            Part::Plain => Span::raw(text),
            Part::Register => Span::styled(text, BYTE_BODY.fg(Color::Reset)),
            Part::Number => Span::styled(text, dos_style(colors.number)),
            Part::Memory => Span::styled(text, dos_style(colors.memory)),
            Part::Status => {
                spans.extend(operand_name(&text, dos_style(colors.name), BYTE_BODY));
                continue;
            }
        });
    }
    if let Some(note) = row_listing.note {
        spans.push(Span::raw(" ; "));
        spans.push(Span::styled(
            escaped_text(&note),
            colors.comment.map(dos_style).unwrap_or_default(),
        ));
    }
    (spans, loaded)
}

/// Say when the instruction runs that stands behind a branch with a delay slot.
fn append_delay_slot(
    spans: &mut Vec<Span<'static>>,
    instruction: &DecodedInstruction,
    colors: CodeColors,
) {
    if let Some(slot) = instruction.delay_slot {
        let style = colors.comment.map_or(BYTE_BODY.fg(Color::White), dos_style);
        spans.extend([Span::raw(" ; "), Span::styled(slot.comment(), style)]);
    }
}

/// Add the keys of the row, each behind its own address: the key of the operand
/// and, behind the value that a literal load reads, the key of that value. In a
/// row that is too long the value is cut first and then the operand, and the
/// keys stay. HIEW 8.63 has no keys in edit.
fn append_keys(
    spans: &mut Vec<Span<'static>>,
    row: &CodeRow,
    loaded: Option<String>,
    layout: InstructionLayout,
) {
    // HIEW 8.63 points a branch to its own address up.
    let source = row.instruction.address;
    let indicator = |label: char, address: VirtualAddress| {
        let arrow = if address <= source { '↑' } else { '↓' };
        [
            Span::raw(format!(" --{arrow}")),
            Span::styled(label.to_string(), BRANCH),
        ]
    };
    let mut first = Vec::new();
    let mut second = Vec::new();
    let address = row
        .branch_target()
        .map(|branch| branch.address)
        .or_else(|| row.operand.map(AddressOperand::address));
    if layout.branch_indicators {
        if let Some((label, address)) = row.branch_label.zip(address) {
            first.extend(indicator(label, address));
            if row.opens_address_cell() {
                first.push(Span::raw(ADDRESS_CELL));
            }
            // A load that reads an address has a second key for it.
            if let Some(pointer) = row.pointer
                && let Some(label) = pointer.label
            {
                second.extend(indicator(label, pointer.target.address));
            }
        } else if row.branch_label.is_none() && row.branch_outside_file && !layout.external_name {
            first.push(Span::raw(" --X"));
        }
    }
    let cells = |spans: &[Span<'_>]| spans.iter().map(Span::width).sum::<usize>();
    let keys = cells(&first) + cells(&second);
    let room = layout.text_width.saturating_sub(cells(spans) + keys);
    let mut value = loaded.map(Span::raw).into_iter().collect::<Vec<_>>();
    if room < cells(&value) {
        // A few digits say nothing.
        if room < 6 {
            value.clear();
        }
        fit_operand(&mut value, room);
    }
    if keys != 0 {
        fit_operand(spans, layout.text_width.saturating_sub(keys));
    }
    spans.extend(first);
    spans.extend(value);
    spans.extend(second);
}

/// Cut the text to `width` cells and mark the cut. Never split a wide or
/// combining character.
fn fit_operand(spans: &mut Vec<Span<'static>>, width: usize) {
    use unicode_segmentation::UnicodeSegmentation;

    if spans.iter().map(Span::width).sum::<usize>() <= width {
        return;
    }
    let mut remaining = width.saturating_sub(1);
    for (index, span) in spans.iter_mut().enumerate() {
        let cells = span.width();
        if cells <= remaining {
            remaining -= cells;
            continue;
        }
        let mut end = 0;
        for grapheme in span.content.graphemes(true) {
            let cells = Span::raw(grapheme).width();
            if cells > remaining {
                break;
            }
            remaining -= cells;
            end += grapheme.len();
        }
        span.content.to_mut().truncate(end);
        spans.truncate(index + 1);
        spans.push(Span::raw("…"));
        break;
    }
}
