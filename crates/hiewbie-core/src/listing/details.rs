//! The complete text of one row, for a screen that is too narrow for it.

use super::{CodeRows, InstructionLayout, TextPart, display_address, wide_display_address};
use crate::{ByteSource, CodeRow};

impl<S: ByteSource> CodeRows<'_, S> {
    /// The parts of `row` with their labels. Nothing is cut, and a part that
    /// the row does not have is left out.
    #[must_use]
    pub fn details(&self, row: &CodeRow) -> Vec<(&'static str, String)> {
        let address = self.address(row);
        let mapped = self.mapped(row);
        let wide = wide_display_address(address);
        let marker = if mapped { '.' } else { ' ' };
        let offset = i128::from(row.offset.get());
        let layout = InstructionLayout {
            wide_address: wide,
            compact: true,
            text_width: usize::MAX,
        };
        let code: String = self
            .operation(row, layout, true)
            .iter()
            .map(|part: &TextPart| part.text.as_ref())
            .collect();
        let bytes: Vec<String> = row
            .instruction
            .bytes()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect();
        let number = |value, marker, wide| display_address(value, marker, wide).trim().to_owned();
        let mut parts = vec![("Address", number(address, marker, wide))];
        if address != offset {
            parts.push(("Offset", number(offset, ' ', wide_display_address(offset))));
        }
        parts.push(("Bytes", bytes.join(" ")));
        if let Some(name) = self.row_name(row, false) {
            parts.push(("Name", name));
        }
        parts.push(("Code", code));
        if let Some(note) = row.instruction.cpu_note {
            parts.push(("CPU", note.comment.to_owned()));
        }
        if let Some(comment) = self.comment(row) {
            parts.push(("Comment", comment));
        }
        parts
    }
}
