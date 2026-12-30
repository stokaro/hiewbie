//! A passive reading of the current frame. No second viewport, position or history.
use super::{
    BinaryFormat, ByteSource, CodeRow, DecodeMode, Editor, FileOffset, Rva, VirtualAddress,
};
use crate::formats::{HeaderFieldValue, macho::field_values};
use crate::instructions::{DecodeStatus, ReturnAddress, decode_in_profile};

const WIDTH: usize = 40;
const GAP: usize = 2;
const MIN_ROWS: usize = 12;

/// Space remaining after the frontend has laid out the ordinary document.
pub struct InspectorSpace {
    column: usize,
    rows: usize,
}

impl InspectorSpace {
    #[must_use]
    pub fn hex(columns: usize, rows: usize, address: usize, stride: usize) -> Option<Self> {
        let used = stride
            .checked_mul(4)?
            .checked_add(6)?
            .checked_add(address)?;
        Self::after(columns, rows, used)
    }

    #[must_use]
    pub fn code(columns: usize, rows: usize, widest_line: usize) -> Option<Self> {
        Self::after(columns, rows, widest_line.max(104))
    }

    fn after(columns: usize, rows: usize, used: usize) -> Option<Self> {
        let column = used.checked_add(GAP)?;
        (rows >= MIN_ROWS && column.checked_add(WIDTH)? <= columns).then_some(Self { column, rows })
    }

    fn panel(self, title: &str, pending: bool) -> Inspector {
        let suffix = if pending { "  [pending]" } else { "" };
        let mut panel = Inspector {
            column: self.column,
            lines: Vec::new(),
            byte_spans: Vec::new(),
            rows: self.rows,
        };
        panel.push(format!("{title}{suffix}"));
        panel
    }
}

/// A bounded set of unstyled lines at a zero-based column, shared by both renderers.
#[derive(Debug, serde::Serialize)]
pub struct Inspector {
    pub column: usize,
    pub lines: Vec<String>,
    /// Preview byte cells as (line, start, end), relative to the line after "│ ".
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub byte_spans: Vec<(usize, usize, usize)>,
    #[serde(skip)]
    rows: usize,
}

impl Inspector {
    fn push(&mut self, line: impl AsRef<str>) {
        if self.lines.len() >= self.rows {
            return;
        }
        let mut text = String::from("│ ");
        // A section name, instruction or diagnostic may contain untrusted text.
        let mut chars = line.as_ref().chars();
        for ch in chars.by_ref().take(WIDTH - 2) {
            text.push(if ch.is_ascii_graphic() || ch == ' ' {
                ch
            } else {
                '?'
            });
        }
        if chars.next().is_some() {
            text.pop();
            text.push('~');
        }
        self.lines.push(text);
    }

    fn explanation(&mut self, text: &str) {
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() {
                if line.len() + 1 + word.len() > WIDTH - 2 {
                    self.push(&line);
                    line.clear();
                } else {
                    line.push(' ');
                }
            }
            if self.lines.len() == self.rows {
                return;
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            self.push(line);
        }
    }

    fn preview_row(&mut self, prefix: &str, bytes: &[u8], instruction: &str) {
        let bytes = hex(bytes);
        let last = prefix.len() + bytes.len();
        self.byte_spans
            .push((self.lines.len(), prefix.len(), last.min(WIDTH - 2)));
        self.push(format!("{prefix}{bytes}{instruction}"));
    }

    fn header_number(
        &mut self,
        image: Option<&crate::formats::Executable>,
        field: &str,
        value: u64,
    ) {
        let interpretation = image
            .filter(|image| matches!(image.format, BinaryFormat::MachO32 | BinaryFormat::MachO64))
            .and_then(|image| field_values::describe(image, field, value));
        if let Some(interpretation) = interpretation {
            let raw = if field.ends_with(".CpuType") {
                format!("0x{value:08X}")
            } else {
                format!("0x{value:X}")
            };
            let line = format!("Value {interpretation} ({raw})");
            if line.len() <= WIDTH - 2 {
                self.push(line);
            } else {
                self.push(format!("Value {raw}"));
                self.explanation(&interpretation);
            }
        } else {
            self.push(format!("Value {value:X}"));
        }
    }

    fn values(&mut self, bytes: &[u8]) {
        let Some(&first) = bytes.first() else {
            self.push("End of file");
            return;
        };
        self.push(format!("Bytes  {}", hex(bytes)));
        self.push(format!("Bits   {first:08b}"));
        self.push(format!("u8     {first:<11} i8  {}", first as i8));
        if let Some(&word) = bytes.first_chunk::<2>() {
            self.push(format!(
                "u16 LE {:<11} i16 {}",
                u16::from_le_bytes(word),
                i16::from_le_bytes(word)
            ));
            self.push(format!(
                "u16 BE {:<11} i16 {}",
                u16::from_be_bytes(word),
                i16::from_be_bytes(word)
            ));
        }
        if let Some(&word) = bytes.first_chunk::<4>() {
            self.push(format!(
                "u32 LE {:<11} i32 {}",
                u32::from_le_bytes(word),
                i32::from_le_bytes(word)
            ));
            self.push(format!(
                "u32 BE {:<11} i32 {}",
                u32::from_be_bytes(word),
                i32::from_be_bytes(word)
            ));
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

impl<S: ByteSource> Editor<S> {
    /// A native partial digit is only a display overlay. The browser has
    /// already staged its high digit in the logical document.
    pub fn inspect_hex(&mut self, space: InspectorSpace, high: Option<u8>) -> Inspector {
        let mut panel = space.panel("At cursor", high.is_some() || self.document.is_dirty());
        panel.push(format!("File   {:08X}", self.cursor.get()));
        let mut bytes = [0; 8];
        let Ok(count) = self.document.read_at(self.cursor, &mut bytes) else {
            panel.push("Bytes unavailable");
            return panel;
        };
        let bytes = &mut bytes[..count];
        if let (Some(first), Some(digit)) = (bytes.first_mut(), high) {
            *first = (digit << 4) | (*first & 15);
        }
        panel.values(bytes);
        if let Some(image) = self.executable()
            && matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
            // This fixed optional-header field precedes the variable tables.
            && let Some(field) = image.fields.iter().take(32).find(|field| {
                field.name == "Optional.AddressOfEntryPoint" && field.range.contains(self.cursor)
            })
        {
            panel.push(format!(
                "PE AddressOfEntryPoint @{:X}",
                field.range.offset.get()
            ));
            if high.is_some() {
                panel.push("Incomplete field edit");
            } else if field.value == 0 {
                panel.push("RVA 0  No entry point");
            } else if let Ok(va) = image.rva_to_va(Rva::new(field.value)) {
                panel.push(format!("RVA {:X}  VA {:X}", field.value, va.get()));
                match image.file_view_offset(va) {
                    Ok(offset) if offset.get() < self.document.len() => {
                        let section = image
                            .regions
                            .iter()
                            .find(|r| r.file.contains(offset))
                            .map_or("", |r| r.name.as_str());
                        panel.push(format!("File {:08X}  {section}", offset.get()));
                    }
                    _ => panel.push("No file-backed entry point"),
                }
            } else {
                panel.push("Entry address unavailable");
            }
        }
        panel
    }

    /// Use the selected row of this frame and the same mapping as Follow.
    /// Decoding a second viewport would replace the current jump labels.
    pub fn inspect_code(
        &mut self,
        space: InspectorSpace,
        row: Option<&CodeRow>,
        partial: bool,
    ) -> Inspector {
        self.inspect_code_with_descriptions(space, row, partial, false)
    }

    pub fn inspect_code_with_descriptions(
        &mut self,
        space: InspectorSpace,
        row: Option<&CodeRow>,
        partial: bool,
        descriptions: bool,
    ) -> Inspector {
        let row = row.filter(|r| r.contains(self.cursor));
        let current = self.analysis.is_current(&self.document);
        if row.is_some()
            && current
            && let Some(header) = self.analysis.decode_header(self.cursor)
        {
            let mut panel = space.panel(header.region.name, partial || self.document.is_dirty());
            panel.push(format!("File  {:08X}", self.cursor.get()));
            if let Some(command) = header.command {
                panel.explanation(&command.name);
            }
            if partial {
                panel.push("Incomplete field edit");
            } else if let Some(field) = header.field {
                panel.explanation(field.name);
                match field.value {
                    HeaderFieldValue::Number(value) => {
                        panel.header_number(self.executable(), field.name, value);
                    }
                    HeaderFieldValue::Bytes(bytes) => {
                        // Mach-O stores these names in fixed-width byte arrays.
                        let name = bytes.split(|&byte| byte == 0).next().unwrap_or_default();
                        panel.push(format!("Value \"{}\"", name.escape_ascii()));
                        panel.push(format!("Bytes {:X}", field.value));
                    }
                }
                if let Some((key, target)) =
                    row.and_then(|row| row.branch_label.zip(row.header_target))
                {
                    panel.push(format!("Key {key}  Hex {:08X}", target.get()));
                }
            } else if let Some(command) = header.command
                && command
                    .target
                    .is_some_and(|target| target.contains(self.cursor))
                && command.record.contains(self.cursor)
            {
                panel.explanation(&command.detail);
            }
            return panel;
        }
        let return_address = row
            .filter(|_| current && !partial)
            .and_then(|row| row.instruction.return_address);
        let explanation = if descriptions && current && !partial {
            row.and_then(|row| {
                row.mode.and_then(|mode| match mode {
                    DecodeMode::Contributed(_) => {
                        self.analysis.describe_contributed(&self.document, row)
                    }
                    _ => crate::instructions::describe(&row.instruction, mode),
                })
            })
        } else {
            None
        };
        let destination = row.is_some_and(|row| {
            row.instruction.indirect_branch
                || row.instruction.direct_branch.is_some()
                || row.external_branch.is_some()
                || row.branch_target().is_some()
                || row.branch_problem().is_some()
        });
        let heading = if return_address.is_some() {
            "Return"
        } else if explanation.is_some() && !destination {
            "Instruction"
        } else {
            "Destination"
        };
        let mut panel = space.panel(heading, partial || self.document.is_dirty());
        let Some(row) = row else {
            panel.push("No instruction at cursor");
            return panel;
        };
        if let Some(text) = &explanation {
            panel.explanation(text);
        }
        if partial {
            panel.push("Incomplete instruction edit");
        } else if !current {
            panel.push("Mapping unavailable after edit");
        } else if let Some(address) = return_address {
            match address {
                ReturnAddress::Stack => panel.push("Address from the stack"),
                ReturnAddress::ArmLink => panel.push("Address from LR"),
                ReturnAddress::Aarch64Register(reg) => panel.push(format!("Address from X{reg}")),
                ReturnAddress::Exception => panel.push("Saved exception address"),
            }
        } else if row.instruction.indirect_branch
            || matches!(
                row.operand,
                Some(crate::instructions::AddressOperand::Indirect { .. })
            )
        {
            panel.push("Indirect branch");
            if let Some(crate::instructions::AddressOperand::Indirect { slot, .. }) = row.operand {
                panel.push(format!("Slot   {:08X}", slot.get()));
            }
            if let Some(problem) = row.branch_problem() {
                panel.explanation(problem);
            }
        } else if let Some(problem) = row.branch_problem().or(row.instruction.branch_unavailable) {
            panel.explanation(problem);
        } else if row.external_branch.is_some() {
            panel.push("External destination");
        } else if row.branch_outside_file || row.map_branch.is_some() {
            if let Some(address) = row
                .branch_virtual_address
                .or(row.map_branch)
                .or_else(|| row.instruction.direct_branch.map(|branch| branch.address))
            {
                panel.push(format!("Target {:08X}", address.get()));
            }
            panel.push("Destination outside file mapping");
        } else if let Some(branch) = row.branch_target() {
            if row.branch_number.is_none() && !self.is_editing() {
                panel.push("No numbered destination");
                return panel;
            }
            if let Some(key) = row.branch_label {
                panel.push(format!("Key {key}  {}", branch.mode));
            } else {
                panel.push(format!("Mode   {}", branch.mode));
            }
            panel.push(format!("VA     {:08X}", branch.address.get()));
            match self.analysis.branch_offset(&mut self.document, branch) {
                Ok(offset) => {
                    panel.push(format!("File   {:08X}", offset.get()));
                    self.preview_destination(&mut panel, offset, branch.address, branch.mode);
                }
                Err(problem) => panel.explanation(&problem.to_string()),
            }
        } else if explanation.is_none() {
            panel.push("No direct branch");
        }
        panel
    }

    fn preview_destination(
        &mut self,
        panel: &mut Inspector,
        offset: FileOffset,
        address: VirtualAddress,
        mode: DecodeMode,
    ) {
        let window = self.analysis.instruction_window(offset);
        if self.is_function_descriptor(offset) || window.data.is_some() {
            panel.push("Destination is data");
            return;
        }
        let guest = match mode {
            DecodeMode::Contributed(name) => Some(name),
            _ => None,
        };
        if window.mode.is_some_and(|m| m != mode)
            || guest.is_some_and(|name| {
                self.analysis
                    .contributed
                    .architecture(name)
                    .is_none_or(|arch| arch.elf_code.is_none())
            })
        {
            panel.push("Preview unavailable for this mode");
            return;
        }
        let mut bytes = [0; 48];
        // Follow validates the first Thumb halfword separately. Include
        // that two-byte read in the total budget even when mapping was cheap.
        let budget = if mode == DecodeMode::Thumb {
            46
        } else {
            bytes.len()
        };
        let length = self.document.len();
        let mut end = window.end.map_or(length, FileOffset::get).min(length);
        if let Some((_, map)) = self.address_map()
            && let Some(room) = map.room(address.get())
        {
            end = end.min(offset.get().saturating_add(room));
        }
        if let Some(image) = self.executable()
            && let Some(region) = image.regions.iter().find(|r| r.file.contains(offset))
            && let Ok(limit) = region.file.end()
        {
            end = end.min(limit.get());
        }
        // Use the names already read for the listing. Looking for the next
        // cached start takes at most one lookup per byte in this window.
        let max_end = offset.get().saturating_add(budget as u64);
        for at in offset.get().saturating_add(1)..end.min(max_end) {
            let at = FileOffset::new(at);
            if self
                .analysis
                .code_symbol(at)
                .is_some_and(|symbol| !symbol.import)
                || self
                    .analysis
                    .code_export(at)
                    .is_some_and(|export| !export.data)
            {
                end = at.get();
                break;
            }
        }
        let limit = end.min(max_end).saturating_sub(offset.get()) as usize;
        let Ok(count) = self.document.read_at(offset, &mut bytes[..limit]) else {
            panel.push("Destination bytes unavailable");
            return;
        };
        let mut batch = if let Some(name) = guest {
            let Some(rows) = self.analysis.preview_contributed(
                &self.document,
                name,
                offset,
                address,
                &bytes[..count],
            ) else {
                panel.push("Preview unavailable for this mode");
                return;
            };
            Some(rows.into_iter())
        } else {
            None
        };
        let profile = self.analysis.instruction_profile(mode);
        let endian = self.decode_context().endian;
        let mut pos = 0;
        while pos < count {
            let Some(va) = address.get().checked_add(pos as u64) else {
                break;
            };
            let va = VirtualAddress::new(va);
            let insn = if let Some(batch) = batch.as_mut() {
                let Some(item) = batch.next() else {
                    return;
                };
                let mut row =
                    crate::instructions::contributed_decoded(&bytes[pos..count], va, &item);
                row.ends_preview_block =
                    batch.len() == 0 || item.targets.iter().any(|target| target.kind.is_code());
                row
            } else {
                let Some(row) = decode_in_profile(&bytes[pos..count], va, profile, endian) else {
                    break;
                };
                row
            };
            if insn.status != DecodeStatus::Decoded || insn.length == 0 || insn.length > count - pos
            {
                panel.push(if insn.status == DecodeStatus::Truncated && max_end < end {
                    "Preview byte limit reached"
                } else if insn.status == DecodeStatus::Truncated {
                    "Truncated instruction"
                } else {
                    "Undecoded bytes"
                });
                return;
            }
            let ends_block = insn.ends_preview_block
                || insn.direct_branch.is_some()
                || insn.x86_far_branch.is_some()
                || insn.indirect_branch
                || insn.branch_unavailable.is_some();
            let file = offset.get() + pos as u64;
            let insn_bytes = &bytes[pos..pos + insn.length];
            let prefix = format!("{file:08X}  ");
            let fits_inline =
                prefix.len() + 3 * insn_bytes.len() + 1 + insn.text.chars().count() <= WIDTH - 2;
            // A long fixed-width slot can fill two lines of dim bytes.
            // Reserve space for the entire instruction before drawing it.
            let byte_rows = if guest.is_some() {
                insn_bytes.len().div_ceil((WIDTH - 1 - prefix.len()) / 3)
            } else {
                1
            };
            let rows_needed = byte_rows + usize::from(!fits_inline);
            let more = !ends_block && (pos + insn.length < count || max_end < end);
            if panel.rows - panel.lines.len() < rows_needed + usize::from(more) {
                panel.push("Preview continues...");
                return;
            }
            if fits_inline {
                panel.preview_row(&prefix, insn_bytes, &format!("  {}", insn.text));
            } else {
                let mut indent = prefix;
                for part in insn_bytes.chunks(insn_bytes.len().div_ceil(byte_rows)) {
                    panel.preview_row(&indent, part, "");
                    if byte_rows > 1 {
                        indent = " ".repeat(indent.len());
                    }
                }
                if guest.is_some() {
                    panel.push(&insn.text);
                } else {
                    panel.push(format!("          {}", insn.text));
                }
            }
            pos += insn.length;
            if ends_block {
                return;
            }
        }
        if max_end < end {
            panel.push("Preview byte limit reached");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Document, MemorySource, ViewMode};
    use crate::{isa_images as isa, macho_names};

    fn hex_space() -> InspectorSpace {
        InspectorSpace::hex(220, 23, 8, 32).unwrap()
    }

    #[test]
    fn structured_decode_separates_headers_from_instructions_across_formats() {
        let mut macho = macho_names::program();
        macho[4..8].copy_from_slice(&0x0100_000c_u32.to_le_bytes());
        macho[macho_names::START..macho_names::START + 4]
            .copy_from_slice(&0xd503_201f_u32.to_le_bytes());
        let elf = isa::elf(
            isa::Header {
                machine: 40,
                wide: false,
                big: false,
                flags: 0,
            },
            &0xe320_f000_u32.to_le_bytes(),
        );
        let pe = isa::pe(0x14c, false, &[0x90, 0xc3]);
        for (image, field, table_at, table_name, entry, mode) in [
            (
                macho,
                "Mach-O magic",
                32,
                "LC_SEGMENT_64",
                macho_names::START as u64,
                DecodeMode::Aarch64,
            ),
            (
                elf,
                "ELF.Magic",
                52,
                "Program[0].Type",
                isa::ELF_OFFSET,
                DecodeMode::Arm,
            ),
            (
                pe,
                "DOS header",
                0x40,
                "PE.Signature",
                isa::PE_OFFSET,
                DecodeMode::X86_32,
            ),
        ] {
            let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
            editor.set_decode_headers(true);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let rows = editor.code_viewport(FileOffset::new(0), 6).unwrap();
            assert_eq!(rows[0].instruction.status, DecodeStatus::Data);
            assert_eq!(rows[0].mode, None);
            assert_eq!(rows[0].instruction.text, field);
            assert!(rows.iter().all(|row| row.branch_label.is_none()));
            let byte_in_header = FileOffset::new(1);
            editor.dispatch(Command::Goto(byte_in_header)).unwrap();
            assert_eq!(
                editor.code_row_start(byte_in_header).unwrap(),
                FileOffset::new(0)
            );
            let panel = editor.inspect_code(
                InspectorSpace::code(180, 23, 104).unwrap(),
                rows.first(),
                false,
            );
            assert!(panel.lines[0].contains("header"), "{panel:?}");
            let rows = editor.code_viewport(FileOffset::new(table_at), 1).unwrap();
            assert_eq!(rows[0].instruction.status, DecodeStatus::Data);
            assert!(rows[0].instruction.text.contains(table_name), "{rows:?}");
            let rows = editor.code_viewport(FileOffset::new(entry), 1).unwrap();
            assert_eq!(rows[0].instruction.status, DecodeStatus::Decoded);
            assert_eq!(rows[0].mode, Some(mode));
            editor.dispatch(Command::SetRaw(true)).unwrap();
            editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
            let rows = editor.code_viewport(FileOffset::new(0), 1).unwrap();
            assert_ne!(rows[0].instruction.status, DecodeStatus::Data);
        }
    }

    #[test]
    fn structured_pe_header_does_not_group_instruction_padding() {
        for pad in [0x90, 0xcc] {
            let mut image = isa::pe(0x14c, false, &[0x90, 0xc3]);
            image[2] = pad;
            image[4] = 1;
            image[8] = 4;
            image[0x18] = 0x40;
            let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
            editor.set_decode_headers(true);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let rows = editor.code_viewport(FileOffset::new(0), 4).unwrap();
            assert_eq!(rows[1].offset.get(), 2);
            assert_eq!(rows[1].instruction.text, "DOS.e_cblp");
            assert_eq!(rows[1].instruction.bytes(), &[pad, 0]);
            assert_eq!(rows[2].offset.get(), 4);

            editor.dispatch(Command::Goto(FileOffset::new(3))).unwrap();
            editor.dispatch(Command::MoveCode(1)).unwrap();
            assert_eq!(editor.cursor().get(), 4);
            editor.dispatch(Command::MoveCode(-1)).unwrap();
            assert_eq!(editor.cursor().get(), 2);
        }
    }

    #[test]
    fn structured_decode_keeps_each_header_field_in_one_row() {
        let image = macho_names::program();
        let field = FileOffset::new(0x68);
        let next = FileOffset::new(0x78);
        let inside = FileOffset::new(0x73);
        let expected = image[0x68..0x78].to_vec();
        let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
        editor.set_decode_headers(true);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::Goto(inside)).unwrap();
        let rows = editor.code_viewport(inside, 2).unwrap();
        assert_eq!(rows[0].offset, field);
        assert_eq!(rows[0].instruction.bytes(), expected);
        assert!(rows[0].instruction.text.ends_with("Section[1].Name"));
        assert_eq!(rows[1].offset, next);
        assert_eq!(editor.cursor(), inside);
        editor.dispatch(Command::MoveCode(1)).unwrap();
        assert_eq!(editor.cursor(), next);
        editor.dispatch(Command::MoveCode(-1)).unwrap();
        assert_eq!(editor.cursor(), field);
    }

    #[test]
    fn inspector_shows_macho_names_and_all_their_stored_bytes() {
        let field = FileOffset::new(0x78);
        for (stored, shown, hex) in [
            (
                *b"__TEXT\0\0\0\0\0\0\0\0\0\0",
                "__TEXT",
                "5F5F5445585400000000000000000000",
            ),
            (
                *b"\x1bA\0\xFF\0\0\0\0\0\0\0\0\0\0\0\0",
                r"\x1bA",
                "1B4100FF000000000000000000000000",
            ),
            (
                *b"_123456789012345",
                "_123456789012345",
                "5F313233343536373839303132333435",
            ),
        ] {
            let mut image = macho_names::program();
            image[0x78..0x88].copy_from_slice(&stored);
            let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
            editor.set_decode_headers(true);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            let cursor = FileOffset::new(field.get() + 1);
            editor.dispatch(Command::Goto(cursor)).unwrap();
            let rows = editor.code_viewport(cursor, 1).unwrap();
            let panel = editor.inspect_code(
                InspectorSpace::code(180, 23, 104).unwrap(),
                rows.first(),
                false,
            );
            assert_eq!(rows[0].instruction.bytes(), stored);
            assert!(panel.lines.contains(&"│ Section[1].SegmentName".into()));
            assert!(
                panel.lines.contains(&format!("│ Value \"{shown}\"")),
                "{panel:?}"
            );
            assert!(panel.lines.contains(&format!("│ Bytes {hex}")), "{panel:?}");
            assert_eq!(editor.cursor(), cursor);
        }
    }

    #[test]
    fn inspector_interprets_macho_fields_and_follows_file_backing() {
        let mut image = macho_names::program();
        image[4..8].copy_from_slice(&0x0100_000c_u32.to_le_bytes());
        let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
        editor.set_decode_headers(true);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        for (offset, expected) in [
            (4, "ARM64 (AArch64) (0x0100000C)"),
            (0x24, "312 bytes (0x138)"),
            (0x44, "4096 bytes (0x1000)"),
            (0x58, "read execute (0x5)"),
        ] {
            let cursor = FileOffset::new(offset);
            editor.dispatch(Command::Goto(cursor)).unwrap();
            let rows = editor.code_viewport(cursor, 1).unwrap();
            let panel = editor.inspect_code(
                InspectorSpace::code(180, 23, 104).unwrap(),
                rows.first(),
                false,
            );
            assert!(
                panel.lines.iter().any(|line| line.contains(expected)),
                "{panel:?}"
            );
            assert!(rows[0].header_target.is_none());
        }

        let cursor = FileOffset::new(0x99);
        editor.dispatch(Command::Goto(cursor)).unwrap();
        let rows = editor.code_viewport(cursor, 1).unwrap();
        let target = FileOffset::new(macho_names::START as u64);
        assert_eq!(rows[0].header_target, Some(target));
        let key = rows[0].branch_number.unwrap();
        let panel = editor.inspect_code(
            InspectorSpace::code(180, 23, 104).unwrap(),
            rows.first(),
            false,
        );
        assert!(panel.lines.contains(&"│ Key 1  Hex 00000470".into()));
        editor.dispatch(Command::FollowBranch(key)).unwrap();
        assert_eq!(editor.cursor(), target);
        assert_eq!(editor.mode(), ViewMode::Hex);
        editor.dispatch(Command::ReturnBranch).unwrap();
        assert_eq!(editor.cursor(), cursor);
        assert_eq!(editor.mode(), ViewMode::Code);
        let (_, section) = editor.code_section(target).unwrap();
        assert_eq!(
            (section.segment.as_str(), section.name.as_str()),
            ("__TEXT", "__text")
        );
    }

    #[test]
    fn inspector_describes_the_active_instruction_without_moving_it() {
        let source = MemorySource::new(vec![0xb8, 42, 0, 0, 0, 0xc3]);
        let mut editor = Editor::new(Document::new(source), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
            .unwrap();
        let rows = editor.code_viewport(FileOffset::new(0), 2).unwrap();
        let panel = |editor: &mut Editor<MemorySource>, row, enabled| {
            editor.inspect_code_with_descriptions(
                InspectorSpace::code(180, 23, 104).unwrap(),
                row,
                false,
                enabled,
            )
        };
        let shown = panel(&mut editor, rows.first(), true);
        assert_eq!(shown.lines, ["│ Instruction", "│ Writes 42 to EAX."]);
        assert_eq!(editor.cursor(), FileOffset::new(0));
        let hidden = panel(&mut editor, rows.first(), false);
        assert_eq!(hidden.lines, ["│ Destination", "│ No direct branch"]);
        editor.dispatch(Command::Goto(FileOffset::new(5))).unwrap();
        let shown = panel(&mut editor, rows.get(1), true);
        assert!(
            shown
                .lines
                .iter()
                .any(|line| line.contains("32-bit offset"))
        );
        assert_eq!(editor.cursor(), FileOffset::new(5));
    }

    #[test]
    fn inspector_names_returns_and_marks_only_the_preview_bytes() {
        for (code, mode, source) in [
            (
                0xd65f_03c0_u32.to_le_bytes().to_vec(),
                DecodeMode::Aarch64,
                "X30",
            ),
            (
                0xd65f_0120_u32.to_le_bytes().to_vec(),
                DecodeMode::Aarch64,
                "X9",
            ),
            (
                0xe12f_ff1e_u32.to_le_bytes().to_vec(),
                DecodeMode::Arm,
                "LR",
            ),
            (vec![0xc3], DecodeMode::X86_32, "stack"),
        ] {
            let panel = preview(code, mode, 23);
            assert!(panel.lines[0].contains("Return"), "{panel:?}");
            assert!(panel.lines[1].contains(source), "{panel:?}");
        }
        let panel = preview(vec![0xeb, 0, 0xc3], DecodeMode::X86_32, 23);
        assert_eq!(panel.byte_spans, [(4, 10, 12)]);
        let line = panel.lines[4].strip_prefix("│ ").unwrap();
        assert_eq!(&line[10..12], "C3");
    }

    fn preview(code: Vec<u8>, mode: DecodeMode, height: usize) -> Inspector {
        let mut editor = Editor::new(Document::new(MemorySource::new(code)), false);
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor.dispatch(Command::SetDecodeMode(Some(mode))).unwrap();
        let rows = editor.code_viewport(editor.cursor(), 4).unwrap();
        editor.inspect_code(
            InspectorSpace::code(180, height, 104).unwrap(),
            rows.first(),
            false,
        )
    }

    #[test]
    fn inspector_shows_more_of_a_call_target_but_stops_at_control_flow() {
        for terminator in [
            &[0xc3][..],
            &[0xff, 0xe0],
            &[0x74, 2],
            &[0xe8, 0, 0, 0, 0],
            &[0xcc],
            &[0xf4],
        ] {
            let mut code = vec![0xe8, 3, 0, 0, 0, 0xcc, 0xcc, 0xcc];
            code.extend([0x50, 0x51, 0x52, 0x53, 0x54]);
            code.extend(terminator);
            code.extend([0xb8, 0xad, 0xde, 0, 0]);
            let sentinel_offset = 13 + terminator.len();
            let text = preview(code, DecodeMode::X86_32, 23).lines.join("\n");
            assert!(text.contains("0000000C  54"), "{text}");
            assert!(
                text.contains(&format!("0000000D  {}", hex(terminator))),
                "{text}"
            );
            assert!(
                !text.contains(&format!("{sentinel_offset:08X}  B8")),
                "{text}"
            );
        }
    }

    #[test]
    fn inspector_stops_at_arm64_return_after_more_than_three_instructions() {
        let code = [
            0x1400_0002_u32, // b +8
            0xd420_0000,     // skipped brk
            0xd503_201f,
            0xd503_201f,
            0xd503_201f,
            0xd503_201f,
            0xd65f_03c0, // ret
            0xd420_0000, // outside the block
        ]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
        let text = preview(code, DecodeMode::Aarch64, 23).lines.join("\n");
        assert!(text.contains("00000014  1F 20 03 D5"), "{text}");
        assert!(text.contains("00000018  C0 03 5F D6"), "{text}");
        assert!(!text.contains("0000001C  00 00 20 D4"), "{text}");
    }

    #[test]
    fn inspector_reports_screen_and_byte_limits_inside_long_blocks() {
        let mut code = vec![0xeb, 0];
        code.extend([0x90; 70]);
        code.push(0xc3);
        let small = preview(code.clone(), DecodeMode::X86_32, 12).lines;
        assert_eq!(small.len(), 12);
        assert!(small[8].contains("90"));
        assert!(small[11].contains("Preview continues"));
        let large = preview(code, DecodeMode::X86_32, 80).lines;
        assert!(large[51].contains("00000031  90"));
        assert!(large[52].contains("Preview byte limit reached"));
        assert_eq!(large.len(), 53);
    }

    #[test]
    fn inspector_checks_complete_values_and_replaces_stale_bytes() {
        let mut editor = Editor::new(Document::new(MemorySource::new(vec![0xe8, 3, 0, 0])), false);
        let full = editor.inspect_hex(hex_space(), None).lines.join("\n");
        assert!(full.contains("u8     232         i8  -24"));
        assert!(full.contains("u16 LE 1000"));
        assert!(full.contains("u16 BE 59395"));
        assert!(full.contains("u32 BE 3892510720"));
        editor.dispatch(Command::BeginEdit).unwrap();
        editor.dispatch(Command::WriteByte(0xff)).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
        let pending = editor.inspect_hex(hex_space(), None).lines.join("\n");
        assert!(pending.contains("[pending]"));
        assert!(pending.contains("Bytes  FF 03 00 00"));
        editor.dispatch(Command::Undo).unwrap();
        editor.dispatch(Command::Goto(FileOffset::new(0))).unwrap();
        assert_eq!(editor.inspect_hex(hex_space(), None).lines.join("\n"), full);
        for at in 1..4 {
            editor.dispatch(Command::Goto(FileOffset::new(at))).unwrap();
            let text = editor.inspect_hex(hex_space(), None).lines.join("\n");
            assert!(!text.contains("u32"));
            assert_eq!(text.contains("u16"), at < 3);
            assert!(text.contains("Bits"));
        }
        editor.dispatch(Command::GotoHexEof).unwrap();
        let eof = editor.inspect_hex(hex_space(), None).lines.join("\n");
        assert!(eof.contains("End of file"));
        assert!(!eof.contains("Bits"));
    }

    #[test]
    fn inspector_short_reads_are_bounded_above_four_gib() {
        use std::cell::Cell;
        use std::io;
        const START: u64 = 1 << 32;
        struct Sparse {
            bytes: Cell<usize>,
            fail: bool,
        }
        impl ByteSource for Sparse {
            fn len(&self) -> u64 {
                START + 0x10000
            }
            fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
                if self.fail {
                    return Ok(0);
                }
                let count = out.len().min(3);
                self.bytes.set(self.bytes.get() + count);
                for (i, b) in out[..count].iter_mut().enumerate() {
                    *b = match offset.get() + i as u64 {
                        START => 0xeb,
                        n if n == START + 1 => 4,
                        _ => 0xc3,
                    };
                }
                Ok(count)
            }
        }
        let source = Sparse {
            bytes: Cell::new(0),
            fail: false,
        };
        let mut editor = Editor::new(Document::new(source), false);
        let bytes = |e: &Editor<Sparse>| e.document().source().bytes.get();
        for i in 0..128 {
            editor
                .dispatch(Command::Goto(FileOffset::new(START + i)))
                .unwrap();
            let before = bytes(&editor);
            let panel = editor.inspect_hex(hex_space(), None);
            assert_eq!(bytes(&editor) - before, 8);
            assert!(panel.lines[1].contains(&format!("{:X}", START + i)));
        }
        editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
        editor
            .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_64)))
            .unwrap();
        editor
            .dispatch(Command::Goto(FileOffset::new(START)))
            .unwrap();
        let rows = editor.code_viewport(editor.cursor(), 4).unwrap();
        let before = bytes(&editor);
        let panel = editor.inspect_code(
            InspectorSpace::code(180, 23, 104).unwrap(),
            rows.first(),
            false,
        );
        assert!(
            panel.lines.join("\n").contains("100000006  C3"),
            "{panel:?}"
        );
        assert_eq!(bytes(&editor) - before, 48);
        let mut broken = Editor::new(
            Document::new(Sparse {
                bytes: Cell::new(0),
                fail: true,
            }),
            false,
        );
        assert!(
            broken
                .inspect_hex(hex_space(), None)
                .lines
                .join("\n")
                .contains("Bytes unavailable")
        );
    }

    #[test]
    fn inspector_rejects_unbacked_and_incomplete_instructions() {
        for (code, expected) in [
            (&[0xeb, 0x30][..], "outside"),
            (&[0xeb, 0, 0xe8, 0][..], "Truncated"),
            (&[0xff, 0xe0][..], "Indirect"),
        ] {
            let mut editor = Editor::new(Document::new(MemorySource::new(code.to_vec())), false);
            editor.dispatch(Command::SetMode(ViewMode::Code)).unwrap();
            editor
                .dispatch(Command::SetDecodeMode(Some(DecodeMode::X86_32)))
                .unwrap();
            let rows = editor.code_viewport(editor.cursor(), 4).unwrap();
            let panel = editor.inspect_code(
                InspectorSpace::code(180, 23, 104).unwrap(),
                rows.first(),
                false,
            );
            assert!(panel.lines.join("\n").contains(expected), "{panel:?}");
        }
        assert!(InspectorSpace::code(180, 23, 139).is_none());
        assert!(InspectorSpace::code(180, 23, 138).is_some());
        assert!(InspectorSpace::hex(180, 23, 8, usize::MAX).is_none());
    }
}
