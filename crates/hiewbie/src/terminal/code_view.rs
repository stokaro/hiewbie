use std::borrow::Cow;

use hiewbie_core::formats::{BinaryFormat, Executable, VirtualAddress};
use hiewbie_core::instructions::{
    AddressOperand, DecodeMode, DecodeStatus, DecodedInstruction, MAX_INSTRUCTION_BYTES,
};
use hiewbie_core::symbols::Symbol;
use hiewbie_core::{ByteSource, CodeRow, Command, DisplayBase, FileOffset};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::hex_view::{
    BYTE_BODY, address_digits, byte_percentbar_fill, display_address, pc_glyph,
    wide_display_address,
};
use super::render::{MARK, SEARCH_HIT, dos_style, set_body_caret};
use super::{EntryColumn, Ui, UiAction, escaped_text};
use crate::hiew_ini::CodeColors;

const SELECTED_BYTE: Style = Style::new().fg(Color::Blue).bg(Color::Gray);
const MODIFIED_BYTE: Style = BYTE_BODY.fg(Color::LightYellow);
const BRANCH: Style = BYTE_BODY.fg(Color::Yellow);

#[derive(Clone, Copy)]
struct InstructionLayout {
    wide_address: bool,
    compact: bool,
    max_labeled_width: Option<usize>,
    /// HIEW 8.63 removes the branch arrows such as `--↓1` while editing.
    branch_indicators: bool,
    /// HIEW 8.63 shows the address and the loaded value of an ARM
    /// PC-relative operand; Alt+F11 Naked keeps the encoded offset.
    resolve_pc_relative: bool,
}

#[derive(Default)]
pub(super) struct CodeViewport {
    pub next_top: Option<FileOffset>,
    pub end: u64,
    pub selected_line: usize,
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn step_opcode_column(&mut self, wider: bool) {
        self.code_opcode_bytes = match (self.code_opcode_bytes, wider) {
            (MAX_INSTRUCTION_BYTES, true) => 0,
            (0, false) => MAX_INSTRUCTION_BYTES,
            (width, true) => width + 1,
            (width, false) => width - 1,
        };
    }

    pub(super) fn place_code_context(&mut self, preceding: usize) {
        self.mode_viewports.reference_cursor = None;
        if let Ok(Some(origin)) = self
            .editor
            .code_context_origin(preceding, self.visible_rows)
        {
            self.top = origin.get();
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
            self.render_scrollbar(frame, body, 0, length, 0);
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
        let requested_opcode_bytes = if editing {
            MAX_INSTRUCTION_BYTES
        } else {
            self.code_opcode_bytes
        };
        let base = self.editor.display_base();
        let based = base.delta() != 0;
        let file_offsets = !editing && self.editor.shows_file_offsets();
        let show_virtual = !editing && !file_offsets && !based;
        let mapped_names = show_virtual && !context.raw;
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
        if import_names {
            self.editor.prepare_code_imports(&rows);
        }
        let position = |row: &CodeRow| {
            if editing || file_offsets || based {
                row.offset.get()
            } else {
                row.instruction.address.get()
            }
        };
        let image = self.editor.executable();
        let pe64 = image.is_some_and(|image| image.format == BinaryFormat::Pe64);
        // HIEW 8.63 shows x86-64 and ARM destinations at file offsets in
        // Decode edit, like the address column.
        let edit_image = if editing
            && !context.raw
            && ((pe64 && context.mode == Some(DecodeMode::X86_64)) || is_arm(context.mode))
        {
            image
        } else {
            None
        };
        let offsets = if based && context.raw {
            CodeOffsets::Raw(context.base)
        } else if file_offsets || based {
            image.map_or(CodeOffsets::Virtual, CodeOffsets::File)
        } else {
            edit_image.map_or(CodeOffsets::Virtual, CodeOffsets::Edit)
        };
        let compact_pe64 = pe64 && !context.raw && body.width < 89;
        let wide = length.saturating_sub(1) > u64::from(u32::MAX)
            || (pe64 && !compact_pe64)
            || ((!compact_pe64 || based)
                && rows
                    .iter()
                    .any(|row| wide_display_address(base.apply(position(row)))));
        let wide_row = wide && body.width >= 36;
        let op_column = if wide_row { 21 } else { 12 };
        // One cell between the opcode and mnemonic holds the incoming label.
        let space = usize::from(body.width).saturating_sub(op_column + 1);
        let compact = body.width < 63;
        let mut opcode_bytes = if compact {
            requested_opcode_bytes.min((space.saturating_sub(12) / 2).max(1))
        } else {
            requested_opcode_bytes
        };
        let layout = InstructionLayout {
            wide_address: wide,
            compact,
            // Reserve at least the selected byte unless the user hid all bytes.
            max_labeled_width: (!editing).then_some(space.saturating_sub(2 * opcode_bytes.min(1))),
            branch_indicators: !editing,
            resolve_pc_relative: self.symbolic_operands,
        };
        // Format operands once, including resolved names, before placing bytes.
        // Share one column across the viewport without changing the user's setting.
        let mut instructions = Vec::with_capacity(rows.len());
        for row in &rows {
            let mapped = row.mapped && show_virtual && (!context.raw || context.base.get() != 0);
            let import = if import_names && mapped && row.mode.is_some_and(DecodeMode::is_x86) {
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
            let mut instruction = instruction_spans(
                row,
                mapped,
                layout,
                base,
                self.code_colors,
                offsets,
                operand_label,
            );
            if context.mode.is_some_and(DecodeMode::is_x86) && ends_procedure(&row.instruction) {
                instruction.extend([Span::raw(" ; "), Span::raw(format!("{}-", "-^".repeat(15)))]);
            }
            let width = instruction.iter().map(Span::width).sum::<usize>();
            // HIEW 8.63 keeps the ARM and Thumb columns and cuts a long row at
            // the right edge, arrow included.
            if !editing && row.branch_label.is_some() && !is_arm(row.mode) {
                opcode_bytes = opcode_bytes.min(space.saturating_sub(width) / 2);
            }
            instructions.push((row, mapped, instruction, width));
        }
        let mnemonic_column = op_column + 2 * opcode_bytes + 1;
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
            let export = if mapped_names && mapped {
                image.and_then(|image| {
                    image
                        .linear_export_name_at(row.offset)
                        .or_else(|| image.ne_export_name_at(row.offset))
                })
            } else {
                None
            };
            let address_field = if let Some(name) = export {
                // Linear and NE table names have already been normalized to
                // printable ASCII; HIEW's NE row also shows the byte after the
                // name, which the owner chose to omit (NE-02).
                let name = &name[..name.len().min(op_column - 3)];
                let label = format!("{name}:");
                format!(" {label:<width$}", width = op_column - 1)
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
                format!(" {address}: ")
            };
            let mut spans = vec![Span::raw(address_field)];
            // If resizing shortened the column, keep the selected byte in the
            // visible part of its instruction, including the edit caret.
            let shown_start = if opcode_bytes != 0
                && opcode_bytes < requested_opcode_bytes
                && code_row_contains(row, cursor)
            {
                ((cursor.get() - offset) as usize).saturating_sub(opcode_bytes - 1)
            } else {
                0
            };
            let shown_end = (shown_start + opcode_bytes).min(row.instruction.length);
            let shown_bytes = &row.instruction.bytes()[shown_start..shown_end];
            for (column_index, byte) in shown_bytes.iter().copied().enumerate() {
                let byte_index = shown_start + column_index;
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
                let column = op_column + 2 * column_index;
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
            spans.push(Span::raw(
                " ".repeat(2 * (opcode_bytes - shown_bytes.len())),
            ));
            let mut labels = rows
                .iter()
                .filter(|_| edit_image.is_none())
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
                instruction.push(Span::raw(" ; "));
                instruction.push(Span::styled(note.comment, BYTE_BODY.fg(Color::White)));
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
            next_top: rows.get(1).map(|row| row.offset),
            end,
            selected_line: rows
                .iter()
                .position(|row| code_row_contains(row, cursor))
                .unwrap_or(if eof { rows.len() } else { 0 }),
        };
        frame.render_widget(Paragraph::new(lines).style(BYTE_BODY), body);
        // Like Hex and Text, Decode fills the bar from the top through the
        // last byte of a 16-byte window after the displayed rows.
        let filled = byte_percentbar_fill(body, end.saturating_add(15), length);
        self.draw_scrollbar(frame, body, 0..filled);
    }

    fn decode_code_viewport(
        &mut self,
        cursor: FileOffset,
    ) -> Result<(Vec<CodeRow>, u64), hiewbie_core::Error> {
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
            self.top = cursor.get();
            rows = self.editor.code_viewport(cursor, self.visible_rows)?;
            end = code_window_end(&rows);
        }
        Ok((rows, end))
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

impl CodeOffsets<'_> {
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
    mapped: bool,
    layout: InstructionLayout,
    base: DisplayBase,
    colors: CodeColors,
    offsets: CodeOffsets<'_>,
    operand_label: Option<OperandLabel<'_>>,
) -> Vec<Span<'static>> {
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
        if instruction.status == DecodeStatus::InvalidForMode && mode == Some(DecodeMode::X86_64) {
            return vec![Span::raw("#UD(64)")];
        }
        let state = match instruction.status {
            DecodeStatus::Unknown if instruction.cpu_note.is_some() => "",
            DecodeStatus::Decoded => unreachable!(),
            DecodeStatus::Data => "",
            DecodeStatus::Unknown => "unknown: ",
            DecodeStatus::InvalidForMode => "invalid mode: ",
            DecodeStatus::InvalidEncoding => "",
            DecodeStatus::Truncated => "truncated: ",
            DecodeStatus::Unsupported => "unsupported: ",
        };
        return vec![Span::raw(format!(
            "{state}{}",
            escaped_text(&instruction.text)
        ))];
    }
    let virtual_label = |name| format!("[virtual] {}", escaped_text(name));
    if !mode.is_some_and(DecodeMode::is_x86) {
        let mut spans = Vec::new();
        if row.thumb_it_unknown {
            spans.push(Span::styled("IT? ", MODIFIED_BYTE));
        }
        if is_arm(mode) {
            spans.extend(arm_spans(row, mapped, layout, base, colors, offsets));
        } else {
            spans.push(Span::raw(escaped_text(&instruction.text)));
        }
        if let Some(OperandLabel::Virtual(name)) = operand_label {
            spans.push(Span::raw(" ; "));
            spans.push(Span::styled(virtual_label(name), dos_style(colors.name)));
        }
        if layout.branch_indicators {
            let width = layout.max_labeled_width.filter(|_| !is_arm(mode));
            append_branch_indicator(&mut spans, row, width);
        }
        return spans;
    }
    let text = instruction.text.as_str();
    let mnemonic = text.strip_prefix("lock ").unwrap_or(text);
    let lock = if mnemonic == text { "" } else { "lock " };
    // HIEW 8.63 shows a size-prefixed far return as plain `retf`.
    let mnemonic = ["data16 ", "data32 ", "data64 "]
        .into_iter()
        .find_map(|prefix| {
            mnemonic
                .strip_prefix(prefix)
                .filter(|text| text.starts_with("push ") || text.starts_with("ret far"))
        })
        .unwrap_or(mnemonic);
    let (name, mut operands) = mnemonic.split_once(' ').unwrap_or((mnemonic, ""));
    let name = match name {
        "pcmpestrm64" => "pcmpestrm",
        "pcmpestri64" => "pcmpestri",
        "vpcmpestrm64" => "vpcmpestrm",
        "vpcmpestri64" => "vpcmpestri",
        _ => name,
    };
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
    let long_mode = mode == Some(DecodeMode::X86_64);
    if matches!(name, "rep" | "repe" | "repne")
        && let Some((operation, _)) = operands.split_once(' ')
        && (long_mode && string_io(operation)
            || matches!(
                operation,
                "movsb"
                    | "movsw"
                    | "movsd"
                    | "movsq"
                    | "cmpsb"
                    | "cmpsw"
                    | "cmpsd"
                    | "cmpsq"
                    | "scasb"
                    | "scasw"
                    | "scasd"
                    | "scasq"
            ))
    {
        let prefix = if name == "repne" { name } else { "rep" };
        return vec![Span::raw(format!("{prefix} {operation}"))];
    }
    let bytes = instruction.bytes();
    let width = instruction.x86_immediate_bytes;
    // The observed scalar and vector forms display the encoded immediate width.
    let exact_immediate = matches!(
        name,
        "add"
            | "or"
            | "adc"
            | "sbb"
            | "and"
            | "sub"
            | "xor"
            | "cmp"
            | "push"
            | "imul"
            | "mov"
            | "test"
            | "vpshufd"
            | "pclmulqdq"
            | "vpclmulqdq"
            | "pcmpestrm"
            | "pcmpestri"
            | "pcmpistrm"
            | "pcmpistri"
            | "vpcmpestrm"
            | "vpcmpestri"
            | "vpcmpistrm"
            | "vpcmpistri"
            | "pinsrb"
            | "pinsrw"
            | "pinsrd"
            | "pinsrq"
            | "insertps"
            | "pextrb"
            | "pextrw"
            | "pextrd"
            | "pextrq"
            | "extractps"
            | "vpinsrb"
            | "vpinsrw"
            | "vpinsrd"
            | "vpinsrq"
            | "vinsertps"
            | "vpextrb"
            | "vpextrw"
            | "vpextrd"
            | "vpextrq"
            | "vextractps"
            | "roundps"
            | "roundpd"
            | "roundss"
            | "roundsd"
            | "palignr"
            | "dpps"
            | "dppd"
            | "mpsadbw"
    ) || is_packed_shift(name);
    let immediate = if exact_immediate && matches!(width, 1 | 2 | 4 | 8) {
        bytes.len().checked_sub(width).map(|start| &bytes[start..])
    } else {
        None
    };
    // HIEW 8.63 never prints `ptr`: a memory size the backend states
    // becomes the short prefix in every mode.
    let qualify_memory = x87_memory_size(name, &mut operands).unwrap_or(true);
    // Far indirect branches use their own mnemonics.
    let (name, mut operands) = match (name, operands.strip_prefix("far ")) {
        ("call", Some(rest)) => ("callf", rest),
        ("jmp", Some(rest)) => ("jmpf", rest),
        _ => (name, operands),
    };
    let memory_size = qualify_memory.then_some(operands).and_then(|memory| {
        [
            ("byte ptr ", "b,"),
            ("word ptr ", "w,"),
            ("dword ptr ", "d,"),
            ("fword ptr ", "f,"),
            ("qword ptr ", "q,"),
            ("tbyte ptr ", "t,"),
        ]
        .into_iter()
        .find_map(|(intel, hiew)| {
            memory.strip_prefix(intel).map(|remaining| {
                operands = remaining;
                hiew
            })
        })
    });
    let stack = if instruction.cpu_note.is_some() {
        // The selected profile already supplies the exact stack operand.
        None
    } else {
        x87_stack_spelling(name, bytes)
    };
    let (name, operands) = stack.unwrap_or_else(|| match name {
        "int3" => ("int", "3"),
        "int1" => ("#ICE1", ""),
        "ret" => operands
            .strip_prefix("far")
            .map_or(("retn", operands), |rest| ("retf", rest.trim_start())),
        "je" => ("jz", operands),
        "jb" => ("jc", operands),
        name if long_mode && string_io(name) => (name, ""),
        "vmrun" | "vmload" | "vmsave" | "skinit" | "invlpga" => (name, ""),
        "jne" => ("jnz", operands),
        "cmove" => ("cmovz", operands),
        "aam" | "aad" if operands == "0xa" => (name, ""),
        "jmp" if instruction.bytes().first() == Some(&0xEB) => ("jmps", operands),
        _ => (vex_mnemonic(name, bytes), operands),
    });
    let lane_operands = lane_operands(name, operands, mode, bytes);
    let operands = lane_operands.as_ref();
    let returns = ends_procedure_name(name);
    let mnemonic_style = if returns {
        BYTE_BODY.fg(Color::Cyan)
    } else {
        BYTE_BODY
    };
    let mut spans = vec![Span::styled(
        if operands.is_empty() {
            format!("{lock}{name}")
        } else if layout.compact || instruction.cpu_note.is_some() {
            format!("{lock}{name} ")
        } else if mapped && instruction.direct_branch.is_some() {
            format!("{name:<12}")
        } else {
            let width = (13 - lock.len()).max(name.len() + 1);
            format!("{lock}{name:<width$}")
        },
        mnemonic_style,
    )];
    if instruction.direct_branch.is_some()
        && let Some(label) = &label
    {
        spans.push(Span::styled(label.clone(), dos_style(colors.name)));
    } else if let Some(target) = instruction.direct_branch.as_ref() {
        let file_target = offsets.branch_offset(row, target.address);
        let value = file_target.map_or_else(
            || {
                if row.branch_outside_file && !mapped {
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
            Ok(address) if mapped && !wide => format!(".{address:09X}"),
            _ => display_address(
                value,
                if mapped || (matches!(offsets, CodeOffsets::File(_)) && file_target.is_none()) {
                    '.'
                } else {
                    '0'
                },
                wide,
            ),
        };
        spans.push(Span::styled(address, dos_style(colors.number)));
    } else if let Some((label, before, after)) = label.and_then(|label| {
        let open = operands.find('[')?;
        let close = operands.find(']')? + 1;
        let start = operands[..open].rfind(',').map_or(0, |comma| comma + 1);
        let after = operands[close..]
            .find(',')
            .map_or("", |comma| &operands[close + comma..]);
        Some((label, &operands[..start], after))
    }) {
        spans.extend(operand_spans(before, name, mode, 0, false, None, colors));
        spans.push(Span::styled(label, dos_style(colors.name)));
        spans.extend(operand_spans(
            after, name, mode, 0, false, immediate, colors,
        ));
    } else if name == "enter"
        && let [.., low, high, level] = *bytes
    {
        // Both fields are unsigned. The comment shows the frame size at its
        // field width when it is printable, and otherwise the nesting level.
        let size = u16::from_le_bytes([low, high]);
        spans.push(Span::styled(
            field_number(u64::from(size), 4),
            dos_style(colors.number),
        ));
        spans.push(Span::raw(","));
        spans.push(Span::styled(
            field_number(u64::from(level), 2),
            dos_style(colors.number),
        ));
        if size >= 0x20 {
            append_immediate_comment(&mut spans, [high, low].into_iter());
        } else if level >= 0x20 {
            append_immediate_comment(&mut spans, std::iter::once(level));
        }
    } else if name == "extrq"
        && width == 1
        && let Some(immediates) = bytes.last_chunk::<2>()
        && let Some((register, _)) = operands.split_once(',')
    {
        spans.extend(operand_spans(register, name, mode, 0, false, None, colors));
        for &byte in immediates {
            spans.push(Span::raw(","));
            append_encoded_number(&mut spans, &[byte], colors);
        }
        // The first non-control byte supplies the glyph, even when printed as a small negative.
        if let Some(&byte) = immediates.iter().find(|&&byte| byte >= 0x20) {
            append_immediate_comment(&mut spans, std::iter::once(byte));
        }
    } else {
        if let Some(size) = memory_size {
            spans.push(Span::styled(size, dos_style(colors.memory)));
        }
        if let Some(AddressOperand::Literal(address)) = row.operand
            && let Some((register, _)) = operands.split_once(',')
        {
            spans.extend(operand_spans(register, name, mode, 0, false, None, colors));
            spans.push(Span::raw(","));
            spans.push(Span::styled(
                absolute_operand(address.get(), mode == Some(DecodeMode::X86_16)),
                dos_style(colors.number),
            ));
        } else {
            let descriptor_uses_32_bit_address = matches!(name, "invept" | "invvpid")
                && long_mode
                && bytes
                    .iter()
                    .take_while(|&&byte| byte != 0x0f)
                    .any(|&byte| byte == 0x67);
            spans.extend(operand_spans(
                operands,
                name,
                mode,
                instruction.x86_displacement_bytes,
                descriptor_uses_32_bit_address,
                immediate,
                colors,
            ));
        }
    }
    if returns {
        // HIEW draws a return's operands and comment in the plain row color.
        for span in spans.iter_mut().skip(1) {
            span.style = BYTE_BODY;
        }
    }
    if layout.branch_indicators {
        append_branch_indicator(&mut spans, row, layout.max_labeled_width);
    }
    spans
}

/// The value HIEW 8.63 shows for a raw-file branch whose destination is
/// outside the file. It computes destinations in 32 bits: a 16-bit short
/// branch is not wrapped at 64 KiB, and a 64-bit destination keeps its low 32
/// bits. Near 16-bit branches wrap at 64 KiB in both programs.
fn hiew_raw_target(instruction: &DecodedInstruction, mode: Option<DecodeMode>, target: u64) -> u64 {
    match mode {
        Some(DecodeMode::X86_64) => target & 0xffff_ffff,
        Some(DecodeMode::X86_16) => match instruction.bytes() {
            [.., 0x70..=0x7f | 0xe0..=0xe3 | 0xeb, displacement] => {
                let next = instruction
                    .address
                    .get()
                    .wrapping_add(instruction.length as u64);
                next.wrapping_add_signed(i64::from(*displacement as i8)) & 0xffff_ffff
            }
            _ => target,
        },
        _ => target,
    }
}

/// The returns after which HIEW 8.63 draws its procedure separator: near and
/// far returns, with or without an immediate, and IRET.
fn ends_procedure_name(name: &str) -> bool {
    matches!(name, "retn" | "retf" | "iret" | "iretd" | "iretq")
}

/// Whether a decoded x86 row ends a procedure, judged on the backend text.
fn ends_procedure(instruction: &DecodedInstruction) -> bool {
    if instruction.status != DecodeStatus::Decoded {
        return false;
    }
    let text = instruction.text.as_str();
    let text = ["data16 ", "data32 ", "data64 "]
        .into_iter()
        .find_map(|prefix| text.strip_prefix(prefix))
        .unwrap_or(text);
    matches!(
        text.split(' ').next(),
        Some("ret" | "iret" | "iretd" | "iretq")
    )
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

fn arm_spans(
    row: &CodeRow,
    mapped: bool,
    layout: InstructionLayout,
    base: DisplayBase,
    colors: CodeColors,
    offsets: CodeOffsets<'_>,
) -> Vec<Span<'static>> {
    use super::arm_listing::{
        MNEMONIC_WIDTH, Part, encoded_pc_relative, listing, resolve_pc_relative,
    };

    let instruction = &row.instruction;
    // A branch target on a mapped row has HIEW's `.` prefix; a PC-relative
    // operand has none in virtual addresses.
    let shown_address = |address: VirtualAddress, branch: bool| {
        let file_target = offsets.branch_offset(row, address);
        let value = file_target.map_or_else(
            || i128::from(address.get()),
            |offset| base.apply(offset.get()),
        );
        let offset_view = if branch {
            matches!(offsets, CodeOffsets::File(_))
        } else {
            matches!(offsets, CodeOffsets::File(_) | CodeOffsets::Edit(_))
        };
        let marker = if (branch && mapped) || (offset_view && file_target.is_none()) {
            "."
        } else {
            ""
        };
        u32::try_from(value).map_or_else(
            |_| display_address(value, '.', true),
            |value| format!("{marker}0{value:08X}"),
        )
    };
    let target = instruction
        .direct_branch
        .as_ref()
        .map(|target| (target.address.get(), shown_address(target.address, true)));
    let mut row_listing = listing(
        &instruction.text,
        row.mode == Some(DecodeMode::Thumb),
        target
            .as_ref()
            .map(|(address, shown)| (*address, shown.as_str())),
    );
    match instruction.address_operand {
        Some(operand) if layout.resolve_pc_relative => {
            let shown = shown_address(operand.address(), false);
            resolve_pc_relative(&mut row_listing, operand, &shown, row.loaded_value);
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
    let mnemonic = escaped_text(&row_listing.mnemonic);
    let mut spans = vec![Span::raw(if row_listing.parts.is_empty() {
        mnemonic
    } else if layout.compact || instruction.cpu_note.is_some() {
        format!("{mnemonic} ")
    } else {
        let width = MNEMONIC_WIDTH - usize::from(row_listing.hangs);
        format!("{mnemonic:<width$}")
    })];
    spans.extend(row_listing.parts.into_iter().map(|(text, part)| {
        let text = escaped_text(&text);
        match part {
            Part::Plain => Span::raw(text),
            Part::Register => Span::styled(text, BYTE_BODY.fg(Color::Reset)),
            Part::Number => Span::styled(text, dos_style(colors.number)),
            Part::Memory => Span::styled(text, dos_style(colors.memory)),
            Part::Status => Span::styled(text, dos_style(colors.name)),
        }
    }));
    if let Some(note) = row_listing.note {
        spans.push(Span::raw(format!(" ; {}", escaped_text(&note))));
    }
    spans
}

fn append_branch_indicator(spans: &mut Vec<Span<'static>>, row: &CodeRow, width: Option<usize>) {
    // HIEW 8.63 points a branch to its own address up.
    let source = row.instruction.address;
    let indicator = |label: char, address: VirtualAddress| {
        let arrow = if address <= source { '↑' } else { '↓' };
        [
            Span::raw(format!(" --{arrow}")),
            Span::styled(label.to_string(), BRANCH),
        ]
    };
    let Some(label) = row.branch_label else {
        if row.branch_outside_file {
            spans.push(Span::raw(" --X"));
        }
        return;
    };
    let Some(address) = row
        .branch_target()
        .map(|branch| branch.address)
        .or_else(|| row.operand.map(AddressOperand::address))
    else {
        return;
    };
    let mut keys = indicator(label, address).to_vec();
    // An ARM literal load that reads an address has a second key for it.
    if let Some(pointer) = row.pointer
        && let Some(label) = pointer.label
    {
        keys.extend(indicator(label, pointer.target.address));
    }
    if let Some(width) = width {
        fit_operand(
            spans,
            width.saturating_sub(keys.iter().map(Span::width).sum()),
        );
    }
    spans.extend(keys);
}

// If even a one-byte column cannot fit the operand, mark the cut explicitly
// and keep the shortcut intact. Never split a wide or combining character.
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

fn x87_memory_size(name: &str, operands: &mut &str) -> Option<bool> {
    if !operands.contains('[') {
        return None;
    }
    let show_size = match name {
        "fldenv" | "fldcw" | "fnstenv" | "fstenv" | "fnstcw" | "fstcw" | "frstor" | "fnsave"
        | "fsave" | "fnstsw" | "fstsw" => false,
        "fisttp" if operands.starts_with("word ptr ") => false,
        "fld" | "fst" | "fstp" | "fild" | "fist" | "fistp" | "fisttp" | "fbld" | "fbstp"
        | "fadd" | "fmul" | "fcom" | "fcomp" | "fsub" | "fsubr" | "fdiv" | "fdivr" | "fiadd"
        | "fimul" | "ficom" | "ficomp" | "fisub" | "fisubr" | "fidiv" | "fidivr" => true,
        _ => return None,
    };
    for register in ["st,", "st(0),"] {
        *operands = operands.strip_prefix(register).unwrap_or(operands);
    }
    for register in [",st", ",st(0)"] {
        *operands = operands.strip_suffix(register).unwrap_or(operands);
    }
    if !show_size && let Some((_, address)) = operands.split_once(" ptr ") {
        *operands = address;
    }
    Some(show_size)
}

fn x87_stack_spelling<'a>(name: &'a str, bytes: &[u8]) -> Option<(&'a str, &'static str)> {
    let &[.., escape @ 0xd8..=0xdf, modrm @ 0xc0..=0xff] = bytes else {
        return None;
    };
    let mnemonic = match (escape, modrm & 0xf8, name) {
        (0xd8, 0xd0 | 0xd8, "fcom" | "fcomp")
        | (0xd9, 0xc0, "fld")
        | (0xd9, 0xc8, "fxch")
        | (0xdd, 0xd0 | 0xd8 | 0xe0 | 0xe8, "fst" | "fstp" | "fucom" | "fucomp") => name,
        // These are reference-view labels for alternate encodings.
        (0xd9, 0xd8, "fstpnce") => "fstp1",
        (0xdc, 0xd0, "fcom") => "fcom2",
        (0xdc, 0xd8, "fcomp") => "fcomp3",
        (0xdd, 0xc8, "fxch") => "fxch4",
        (0xde, 0xd0, "fcomp") => "fcomp5",
        (0xdf, 0xc8, "fxch") => "fxch7",
        (0xdf, 0xd0, "fstp") => "fstp8",
        (0xdf, 0xd8, "fstp") => "fstp9",
        _ => return None,
    };
    const STACK: [&str; 8] = [
        "st(0)", "st(1)", "st(2)", "st(3)", "st(4)", "st(5)", "st(6)", "st(7)",
    ];
    Some((mnemonic, STACK[usize::from(modrm & 7)]))
}

fn string_io(name: &str) -> bool {
    matches!(name, "insb" | "insw" | "insd" | "outsb" | "outsw" | "outsd")
}

/// An unsigned field as HIEW prints it: decimal up to nine, otherwise
/// hexadecimal padded to the field's digits after a leading zero.
fn field_number(value: u64, digits: usize) -> String {
    if value <= 9 {
        value.to_string()
    } else {
        format!("0{value:0>digits$X}")
    }
}

fn hex_literal(digits: &str) -> String {
    if digits.len() == 1 && digits.as_bytes()[0].is_ascii_digit() {
        digits.to_owned()
    } else {
        format!("0{}", digits.to_ascii_uppercase())
    }
}

fn absolute_operand(address: u64, short: bool) -> String {
    if address < 10 {
        address.to_string()
    } else if address > u64::from(u32::MAX) {
        address_digits(address, true)
    } else if short && address <= u64::from(u16::MAX) {
        format!("{address:05X}")
    } else {
        format!("{address:09X}")
    }
}

fn memory_operand(source: &str, mode: Option<DecodeMode>, displacement_bytes: usize) -> String {
    if let Some(digits) = source.strip_prefix("0x")
        && let Ok(address) = u64::from_str_radix(digits, 16)
    {
        let short = displacement_bytes == 2
            || (displacement_bytes == 0 && mode == Some(DecodeMode::X86_16));
        return format!("[{}]", absolute_operand(address, short));
    }
    let mut result = String::new();
    let mut negative = false;
    let mut implicit_zero = displacement_bytes != 0;
    for term in source.split_inclusive(['+', '-']) {
        let sign = term.ends_with('-');
        let term = term.trim_end_matches(['+', '-']);
        if let Some(displacement) = term.strip_prefix("0x") {
            implicit_zero = false;
            let sign = if negative { "-" } else { "" };
            let digits = displacement.to_ascii_uppercase();
            if digits.len() == 1 && digits.as_bytes()[0].is_ascii_digit() {
                result.push_str(&format!("[{sign}{digits}]"));
            } else {
                let width = displacement_bytes * 2;
                result.push_str(&format!("[{sign}0{digits:0>width$}]"));
            }
        } else if let Some((register, scale)) = term.split_once('*') {
            result.push_str(&format!("[{register}]*{scale}"));
        } else {
            result.push_str(&format!("[{term}]"));
        }
        negative = sign;
    }
    if implicit_zero {
        result.push_str("[0]");
    }
    result
}

fn is_packed_shift(mnemonic: &str) -> bool {
    matches!(
        mnemonic.strip_prefix('v').unwrap_or(mnemonic),
        "psllw"
            | "pslld"
            | "psllq"
            | "pslldq"
            | "psraw"
            | "psrad"
            | "psrlw"
            | "psrld"
            | "psrlq"
            | "psrldq"
    )
}

fn signed_memory_address(
    operand: &str,
    mnemonic: &str,
    mode: Option<DecodeMode>,
    displacement_bytes: usize,
    descriptor_uses_32_bit_address: bool,
) -> Option<String> {
    let signed_address = matches!(
        mnemonic,
        "pcmpestrm"
            | "pcmpestri"
            | "pcmpistrm"
            | "pcmpistri"
            | "vpcmpestrm"
            | "vpcmpestri"
            | "vpcmpistrm"
            | "vpcmpistri"
            | "crc32"
            | "invept"
            | "invvpid"
    ) || is_packed_shift(mnemonic);
    if mode != Some(DecodeMode::X86_64) || displacement_bytes != 4 || !signed_address {
        return None;
    }
    let value = u64::from_str_radix(operand.strip_prefix("0x")?, 16).ok()?;
    let value = if descriptor_uses_32_bit_address {
        u32::try_from(value).ok()? as i32
    } else {
        i32::try_from(value as i64).ok()?
    };
    // The reference displays the negative address in signed form for these operands.
    (value < 0).then(|| format!("[-{:09X}]", value.unsigned_abs()))
}

fn operand_spans(
    operands: &str,
    mnemonic: &str,
    mode: Option<DecodeMode>,
    displacement_bytes: usize,
    descriptor_uses_32_bit_address: bool,
    immediate: Option<&[u8]>,
    colors: CodeColors,
) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut source = operands;
    while !source.is_empty() {
        if let Some((memory, size)) = sized_memory_operand(source, mnemonic) {
            if !size.is_empty() {
                spans.push(Span::styled(size, dos_style(colors.memory)));
            }
            source = memory;
        }
        let segment = ["cs:", "ds:", "es:", "fs:", "gs:", "ss:"]
            .into_iter()
            .find(|segment| source.starts_with(segment))
            .unwrap_or("");
        if let Some(memory) = source[segment.len()..].strip_prefix('[')
            && let Some(end) = memory.find(']')
        {
            let operand = &memory[..end];
            let address = signed_memory_address(
                operand,
                mnemonic,
                mode,
                displacement_bytes,
                descriptor_uses_32_bit_address,
            )
            .unwrap_or_else(|| memory_operand(operand, mode, displacement_bytes));
            spans.push(Span::styled(
                format!("{segment}{address}"),
                dos_style(colors.memory),
            ));
            source = &memory[end + 1..];
        } else if let Some((register, remaining)) = punctuated_register(source) {
            spans.push(Span::styled(
                register.to_owned(),
                BYTE_BODY.fg(Color::Reset),
            ));
            source = remaining;
        } else if let Some(remaining) = source.strip_prefix("0x") {
            let end = remaining
                .find(|value: char| !value.is_ascii_hexdigit())
                .unwrap_or(remaining.len());
            let number = &remaining[..end];
            if end == remaining.len()
                && let Some(bytes) = immediate
            {
                append_encoded_immediate(&mut spans, bytes, colors);
                break;
            }
            spans.push(Span::styled(hex_literal(number), dos_style(colors.number)));
            if end == remaining.len()
                && let Ok(value) = u64::from_str_radix(number, 16)
                && value >= 0x20
            {
                let bytes = value.to_be_bytes();
                let first = bytes.iter().position(|byte| *byte != 0).unwrap_or(0);
                append_immediate_comment(&mut spans, bytes[first..].iter().copied());
            }
            source = &remaining[end..];
        } else {
            let end = source
                .find(|value: char| !value.is_ascii_alphanumeric())
                .unwrap_or(source.len());
            let value = source.chars().next().unwrap();
            let length = if end == 0 { value.len_utf8() } else { end };
            let style = if value.is_ascii_digit() {
                dos_style(colors.number)
            } else if value.is_ascii_alphabetic() {
                BYTE_BODY.fg(Color::Reset)
            } else {
                BYTE_BODY
            };
            spans.push(Span::styled(escaped_text(&source[..length]), style));
            source = &source[length..];
        }
    }
    spans
}

// Match the observed instruction column while keeping the architectural
// mnemonic available to the assembly editor and headless callers.
fn vex_mnemonic<'a>(name: &'a str, bytes: &[u8]) -> &'a str {
    let alternate = match name {
        "vpaddb" => "vpsubq",
        "vpsubb" => "vpaddb",
        "vpsubw" => "vpsubb",
        "vpsubd" => "vpsubw",
        "vpsubq" => "vpsubd",
        _ => return name,
    };
    let lead = bytes
        .iter()
        .copied()
        .find(|byte| !matches!(byte, 0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 | 0x67));
    if matches!(lead, Some(0xc4 | 0xc5)) {
        alternate
    } else {
        name
    }
}

// These spellings are confined to the native Code view. Assembly and
// headless callers keep the architectural register names.
fn lane_operands<'a>(
    mnemonic: &str,
    operands: &'a str,
    mode: Option<DecodeMode>,
    bytes: &[u8],
) -> Cow<'a, str> {
    if mode == Some(DecodeMode::X86_32)
        && matches!(mnemonic, "vblendvps" | "vblendvpd" | "vpblendvb")
        && let Some(&immediate) = bytes.last()
        && immediate >= 0x80
        && let Some((sources, register)) = operands.rsplit_once(',')
        && let Some(vector) = register.get(..3)
    {
        return Cow::Owned(format!("{sources},{vector}{}", immediate >> 4));
    }
    if mode != Some(DecodeMode::X86_64) {
        return Cow::Borrowed(operands);
    }
    let position = match mnemonic {
        "pextrb" | "pextrw" | "extractps" | "vpextrb" | "vpextrw" | "vextractps" => 0,
        "vpinsrb" => 2,
        _ => return Cow::Borrowed(operands),
    };
    let mut prefix = bytes
        .iter()
        .copied()
        .skip_while(|byte| matches!(byte, 0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 | 0x66 | 0x67));
    let wide = match prefix.next() {
        Some(0xc4) => prefix.nth(1).is_some_and(|flags| flags & 0x80 != 0),
        Some(0x48..=0x4f) => true,
        _ => false,
    };
    if !wide {
        return Cow::Borrowed(operands);
    }

    let start = if position == 0 {
        0
    } else {
        let Some((end, _)) = operands.match_indices(',').nth(position - 1) else {
            return Cow::Borrowed(operands);
        };
        end + 1
    };
    let Some((register, remainder)) = operands[start..].split_once(',') else {
        return Cow::Borrowed(operands);
    };
    let Some(register) = wide_lane_register(register) else {
        return Cow::Borrowed(operands);
    };
    Cow::Owned(format!("{}{register},{remainder}", &operands[..start]))
}

fn wide_lane_register(register: &str) -> Option<&str> {
    match register {
        "eax" => Some("rax"),
        "ecx" => Some("rcx"),
        "edx" => Some("rdx"),
        "ebx" => Some("rbx"),
        "esp" => Some("rsp"),
        "ebp" => Some("rbp"),
        "esi" => Some("rsi"),
        "edi" => Some("rdi"),
        "r8d" | "r9d" | "r10d" | "r11d" | "r12d" | "r13d" | "r14d" | "r15d" => {
            register.strip_suffix('d')
        }
        _ => None,
    }
}

/// The memory size of a later operand. HIEW 8.63 never prints `ptr`: a stated
/// size becomes the short prefix, and the BOUND bounds pair has none.
fn sized_memory_operand<'a>(source: &'a str, mnemonic: &str) -> Option<(&'a str, &'static str)> {
    const SIZES: [(&str, &str); 6] = [
        ("byte ptr ", "b,"),
        ("word ptr ", "w,"),
        ("dword ptr ", "d,"),
        ("fword ptr ", "f,"),
        ("qword ptr ", "q,"),
        ("tbyte ptr ", "t,"),
    ];
    match mnemonic {
        "vcvtpd2ps" | "vcvtpd2dq" | "vcvttpd2dq" => source
            .strip_prefix("xmmword ptr ")
            .or_else(|| source.strip_prefix("ymmword ptr "))
            .map(|memory| (memory, "")),
        "bound" => SIZES
            .into_iter()
            .find_map(|(prefix, _)| source.strip_prefix(prefix).map(|memory| (memory, ""))),
        _ => SIZES
            .into_iter()
            .find_map(|(prefix, size)| source.strip_prefix(prefix).map(|memory| (memory, size))),
    }
}

fn append_encoded_immediate(spans: &mut Vec<Span<'static>>, bytes: &[u8], colors: CodeColors) {
    append_encoded_number(spans, bytes, colors);
    if bytes.iter().any(|&byte| byte >= 0x20) {
        append_immediate_comment(spans, bytes.iter().rev().copied());
    }
}

fn append_encoded_number(spans: &mut Vec<Span<'static>>, bytes: &[u8], colors: CodeColors) {
    let mut buffer = [0; 8];
    buffer[..bytes.len()].copy_from_slice(bytes);
    let value = u64::from_le_bytes(buffer);
    let shift = 64 - bytes.len() * 8;
    let signed = ((value << shift) as i64) >> shift;
    let literal = if (-9..=9).contains(&signed) {
        signed.to_string()
    } else if value > u64::from(u32::MAX) {
        format!("{:08X}`{:08X}", value >> 32, value as u32)
    } else {
        let digits = bytes.len().min(4) * 2;
        format!("0{value:0>digits$X}")
    };
    // Split qwords can begin with A-F. HIEW uses the name color for those cells.
    let color = if matches!(literal.as_bytes().first(), Some(b'A'..=b'F')) {
        colors.name
    } else {
        colors.number
    };
    spans.push(Span::styled(literal, dos_style(color)));
}

fn append_immediate_comment(spans: &mut Vec<Span<'static>>, bytes: impl Iterator<Item = u8>) {
    let text: String = bytes.map(pc_glyph).collect();
    spans.push(Span::raw(" ;"));
    spans.push(Span::styled(
        format!("'{text}'"),
        BYTE_BODY.fg(Color::White),
    ));
}

fn punctuated_register(source: &str) -> Option<(&str, &str)> {
    for register in ["mm?", "CR?"] {
        if let Some(tail) = source.strip_prefix(register) {
            return Some((register, tail));
        }
    }
    let tail = source.strip_prefix("st")?;
    if matches!(tail.as_bytes(), [b'(', b'0'..=b'7', b')', ..]) {
        Some(source.split_at(5))
    } else if tail.is_empty() || tail.starts_with(',') {
        Some(("st(0)", tail))
    } else {
        None
    }
}
