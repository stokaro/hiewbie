//! A passive reading of the current frame. No second viewport, position or history.
use super::{
    BinaryFormat, ByteSource, CodeRow, DecodeMode, Editor, FileOffset, Rva, VirtualAddress,
};
use crate::instructions::{DecodeStatus, decode_in_profile};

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
        let mut panel = space.panel("Destination", partial || self.document.is_dirty());
        let Some(row) = row.filter(|r| r.contains(self.cursor)) else {
            panel.push("No instruction at cursor");
            return panel;
        };
        if partial {
            panel.push("Incomplete instruction edit");
        } else if !self.analysis.is_current(&self.document) {
            panel.push("Mapping unavailable after edit");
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
                panel.push(problem);
            }
        } else if let Some(problem) = row.branch_problem().or(row.instruction.branch_unavailable) {
            panel.push(problem);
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
                Err(problem) => panel.push(problem.to_string()),
            }
        } else {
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
        if matches!(mode, DecodeMode::Contributed(_)) || window.mode.is_some_and(|m| m != mode) {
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
        let mut end = window.end.map_or(self.document.len(), FileOffset::get);
        if let Some(image) = self.executable()
            && let Some(region) = image.regions.iter().find(|r| r.file.contains(offset))
            && let Ok(limit) = region.file.end()
        {
            end = end.min(limit.get());
        }
        let limit = end.saturating_sub(offset.get()).min(budget as u64) as usize;
        let Ok(count) = self.document.read_at(offset, &mut bytes[..limit]) else {
            panel.push("Destination bytes unavailable");
            return;
        };
        let profile = self.analysis.instruction_profile(mode);
        let endian = self.decode_context().endian;
        let mut pos = 0;
        for _ in 0..3 {
            let Some(va) = address.get().checked_add(pos as u64) else {
                break;
            };
            let Some(insn) =
                decode_in_profile(&bytes[pos..count], VirtualAddress::new(va), profile, endian)
            else {
                break;
            };
            if insn.status != DecodeStatus::Decoded || insn.length == 0 || insn.length > count - pos
            {
                panel.push(if insn.status == DecodeStatus::Truncated {
                    "Truncated instruction"
                } else {
                    "Undecoded bytes"
                });
                break;
            }
            panel.push(format!(
                "{:08X}  {}",
                offset.get() + pos as u64,
                hex(&bytes[pos..pos + insn.length])
            ));
            panel.push(format!("          {}", insn.text));
            pos += insn.length;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Document, MemorySource, ViewMode};

    fn hex_space() -> InspectorSpace {
        InspectorSpace::hex(220, 23, 8, 32).unwrap()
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
