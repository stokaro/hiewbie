//! The text of a printed block (Shift+F4): the rows of the view with room for
//! every byte, operand and comment.

use std::collections::HashMap;
use std::io::Write as _;

use hiewbie::file::{BlockPrinter, FileSource};
use hiewbie_core::formats::{BinaryFormat, FileRange};
use hiewbie_core::listing::{
    CodeRows, InstructionLayout, RowSettings, append_cpu_note, bundle_joint, display_address,
    read_names, wide_display_address,
};
use hiewbie_core::{ByteSource, Editor, Error, FileOffset, ViewMode};

use super::Ui;
use super::hex_view::{hex_address, wide_title_format};
use super::text_encoding::{HexTable, utf8_hex_glyphs};

const ROWS: usize = 64;
const HEX_ROW: usize = 16;
/// The longest part of a UTF-8 character on each side of a row.
const CONTEXT: usize = 3;

/// The keys of a row: the one of the operand and the one of the value that it
/// reads.
type RowKeys = (Option<char>, Option<char>);

pub(super) struct ViewPrinter<'a> {
    settings: RowSettings<'a>,
    /// The user hid the opcode column. Another width does not matter here: the
    /// text has all bytes.
    hides_opcodes: bool,
    table: HexTable<'a>,
    /// The first row on the screen, and how many rows it has.
    screen: (FileOffset, usize),
    /// The keys on the screen. HIEW 8.63 prints them and no others.
    keys: Option<HashMap<FileOffset, RowKeys>>,
}

impl<S: ByteSource> Ui<S> {
    /// The editor, and the printer of its present view.
    pub(super) fn printer(&mut self) -> (&mut Editor<S>, ViewPrinter<'_>) {
        let printer = ViewPrinter {
            settings: RowSettings {
                symbolic: self.symbolic_operands,
                readable_names: false,
                ordinals: &self.ne_ordinals,
            },
            hides_opcodes: self.code_opcode_bytes == Some(0),
            table: self.text.encoding.hex_table(),
            screen: (FileOffset::new(self.top), self.visible_rows),
            keys: None,
        };
        (&mut self.editor, printer)
    }
}

fn screen_keys<S: ByteSource>(
    editor: &mut Editor<S>,
    (top, rows): (FileOffset, usize),
) -> Result<HashMap<FileOffset, RowKeys>, Error> {
    let rows = editor.code_viewport(top, rows)?;
    let keys = rows.iter().map(|row| {
        let value = row.pointer.and_then(|pointer| pointer.label);
        (row.offset, (row.branch_label, value))
    });
    Ok(keys.collect())
}

impl BlockPrinter for ViewPrinter<'_> {
    fn print(
        &mut self,
        editor: &mut Editor<FileSource>,
        block: FileRange,
        start: FileOffset,
        output: &mut Vec<u8>,
    ) -> Result<FileOffset, Error> {
        self.print_rows(editor, block, start, output)
    }
}

impl ViewPrinter<'_> {
    pub(super) fn print_rows<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        block: FileRange,
        start: FileOffset,
        output: &mut Vec<u8>,
    ) -> Result<FileOffset, Error> {
        let end = FileOffset::new(block.offset.get().saturating_add(block.len));
        if editor.mode() == ViewMode::Code {
            self.print_code(editor, start, end, output)
        } else {
            self.print_hex(editor, block.offset, start, end, output)
        }
    }

    /// As HIEW 8.63, print the last instruction whole, put a name on its own
    /// line and keep only the keys that are on the screen.
    fn print_code<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        start: FileOffset,
        end: FileOffset,
        output: &mut Vec<u8>,
    ) -> Result<FileOffset, Error> {
        let mut rows = editor.block_code_rows(start, end, ROWS)?;
        let keys = match &mut self.keys {
            Some(keys) => keys,
            keys => keys.insert(screen_keys(editor, self.screen)?),
        };
        for row in &mut rows {
            let (key, value_key) = keys.get(&row.offset).copied().unwrap_or_default();
            row.branch_label = key;
            if let Some(pointer) = &mut row.pointer {
                pointer.label = value_key;
            }
        }
        let names = read_names(
            editor,
            self.settings.symbolic,
            self.settings.readable_names,
            &rows,
        );
        let view = CodeRows::new(editor, self.settings, names);
        let pe64 = view
            .image
            .is_some_and(|image| image.format == BinaryFormat::Pe64);
        let wide = view.long_file() || view.long_image() || (pe64 && !view.context.raw);
        let column = view.opcode_column(self.hides_opcodes.then_some(0), wide, usize::MAX);
        let layout = InstructionLayout {
            wide_address: wide,
            compact: false,
            text_width: usize::MAX,
        };
        let mut next = start;
        for row in &rows {
            if row.offset != next || row.offset >= end {
                break;
            }
            if let Some(name) = view.name(row) {
                write!(output, "{name}\r\n").map_err(printing)?;
            }
            let marker = if view.mapped(row) { '.' } else { ' ' };
            let address = display_address(view.address(row), marker, wide);
            let bundle = view.bundle_row(row);
            // The rows of a bundle after the first one have no address.
            let address = match bundle {
                Some(bundle) if bundle.slot > 0 => " ".repeat(address.len()),
                _ => address,
            };
            write!(output, "{address}:{}", bundle_joint(bundle)).map_err(printing)?;
            let bytes = match row.instruction.bytes() {
                _ if self.hides_opcodes => &[],
                bytes => bytes,
            };
            for byte in bytes {
                write!(output, "{byte:02X}").map_err(printing)?;
            }
            let gap = " ".repeat(2 * column.shown.saturating_sub(bytes.len()) + 1);
            output.extend_from_slice(gap.as_bytes());
            let mut parts = view.instruction(row, layout);
            append_cpu_note(row, &mut parts, usize::MAX);
            let text: String = parts.iter().map(|part| part.text.as_ref()).collect();
            write!(output, "{}\r\n", text.trim_end()).map_err(printing)?;
            next = FileOffset::new(next.get() + row.instruction.length as u64);
        }
        Ok(next.min(end))
    }

    fn print_hex<S: ByteSource>(
        &self,
        editor: &mut Editor<S>,
        first: FileOffset,
        start: FileOffset,
        end: FileOffset,
        output: &mut Vec<u8>,
    ) -> Result<FileOffset, Error> {
        // The words of a Unicode table can start at an odd byte. The byte in
        // front of the first word has a row of its own.
        let phase = match self.table {
            HexTable::Unicode { odd, .. } => u64::from(odd),
            _ => 0,
        };
        let lone = start.get() < phase;
        let words = matches!(self.table, HexTable::Unicode { .. }) && !lone;
        let row_start = start.get() - (start.get() - phase.min(start.get())) % HEX_ROW as u64;
        let stop = end.get().min(if lone {
            phase
        } else {
            row_start.saturating_add((ROWS * HEX_ROW) as u64)
        });
        let before = (start.get().min(CONTEXT as u64)) as usize;
        let read = FileOffset::new(start.get() - before as u64);
        let count = (stop - start.get()) as usize;
        let mut bytes = vec![0; before + count + CONTEXT];
        let filled = editor.document_mut().read_at(read, &mut bytes)?;
        if filled < before + count {
            return Err(Error::Block("the block became shorter"));
        }
        bytes.truncate(filled);
        let glyphs = match self.table {
            HexTable::Utf8 => utf8_hex_glyphs(&bytes),
            table => bytes.iter().map(|&byte| table.byte_glyph(byte)).collect(),
        };
        let wide = editor
            .executable()
            .is_some_and(|image| wide_title_format(image.format))
            || wide_block(editor, first, end);
        let length = editor.document().len();
        let cell = |offset: u64| {
            (start.get()..stop)
                .contains(&offset)
                .then(|| (offset - read.get()) as usize)
        };
        for row in (row_start..stop).step_by(HEX_ROW) {
            let (address, mapped) = hex_address(editor, FileOffset::new(row));
            let address = display_address(address, if mapped { '.' } else { ' ' }, wide);
            let mut digits = String::new();
            let mut characters = String::new();
            for unit in 0..if words { HEX_ROW / 2 } else { 0 } {
                let low_at = row.checked_add(2 * unit as u64);
                let low = low_at.and_then(cell).map(|at| bytes[at]);
                let high = low_at
                    .and_then(|at| at.checked_add(1))
                    .and_then(cell)
                    .map(|at| bytes[at]);
                // As in Hex, half a word at the end of the file has zeros and
                // no character.
                let half = high.is_none() && low.is_some() && low_at == Some(length - 1);
                for byte in [high.or(half.then_some(0)), low] {
                    match byte {
                        Some(byte) => digits.push_str(&format!("{byte:02X}")),
                        None => digits.push_str("  "),
                    }
                }
                characters.push(match (low, high) {
                    (Some(low), Some(high)) => {
                        self.table.word_glyph(u16::from_le_bytes([low, high]))
                    }
                    _ if half => '?',
                    _ => ' ',
                });
                digits.push(if unit == 3 { '-' } else { ' ' });
            }
            for index in 0..if words { 0 } else { HEX_ROW } {
                // The last row of a 64-bit file ends at its last byte.
                let at = row.checked_add(index as u64).and_then(cell);
                match at {
                    Some(at) => {
                        digits.push_str(&format!("{:02X}", bytes[at]));
                        characters.push(glyphs[at]);
                    }
                    None => {
                        digits.push_str("  ");
                        characters.push(' ');
                    }
                }
                digits.push(if matches!(index, 3 | 7 | 11) {
                    '-'
                } else {
                    ' '
                });
            }
            write!(output, "{address}:  {digits} {characters}\r\n").map_err(printing)?;
        }
        Ok(FileOffset::new(stop))
    }
}

/// Whether an address of the block needs more than 32 bits.
fn wide_block<S: ByteSource>(editor: &Editor<S>, first: FileOffset, end: FileOffset) -> bool {
    let last = FileOffset::new(end.get() - 1);
    [first, last]
        .into_iter()
        .any(|offset| wide_display_address(hex_address(editor, offset).0))
}

fn printing(error: std::io::Error) -> Error {
    Error::Analysis(format!("writing a printed row: {error}"))
}
