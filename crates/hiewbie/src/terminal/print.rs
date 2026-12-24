//! The text of a printed block (Shift+F4): the rows of the view with room for
//! every byte, operand and comment.

use std::collections::HashMap;
use std::io::Write as _;

use hiewbie::file::{BlockPrinter, FileSource};
use hiewbie_core::formats::{BinaryFormat, FileRange};
use hiewbie_core::{ByteSource, Editor, Error, FileOffset, ViewMode};
use ratatui::text::Span;

use super::Ui;
use super::code_rows::{CodeRows, InstructionLayout, RowSettings, bundle_joint, read_names};
use super::hex_view::{display_address, hex_address, wide_display_address};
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
    /// The width of the opcode column that the user set, in bytes.
    opcode_bytes: Option<usize>,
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
                colors: self.code_colors,
                ordinals: &self.ne_ordinals,
            },
            opcode_bytes: self.code_opcode_bytes,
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
            self.print_code(editor, block.offset, start, end, output)
        } else {
            self.print_hex(editor, block.offset, start, end, output)
        }
    }

    /// As HIEW 8.63, print the last instruction whole, put a name on its own
    /// line and keep only the keys that are on the screen.
    fn print_code<S: ByteSource>(
        &mut self,
        editor: &mut Editor<S>,
        first: FileOffset,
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
        let wide_ends = wide_block(editor, first, end);
        let names = read_names(editor, self.settings.symbolic, &rows);
        let view = CodeRows::new(editor, self.settings, names);
        let pe64 = view
            .image
            .is_some_and(|image| image.format == BinaryFormat::Pe64);
        let wide = wide_ends || view.long_image() || (pe64 && !view.context.raw);
        let column = view.opcode_column(self.opcode_bytes, wide, usize::MAX);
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
            let bytes = row.instruction.bytes();
            let cut = bytes.len() > column.shown;
            let shown = if cut {
                column.shown.saturating_sub(1)
            } else {
                bytes.len()
            };
            for byte in &bytes[..shown] {
                write!(output, "{byte:02X}").map_err(printing)?;
            }
            let rest = if cut && column.shown != 0 { "… " } else { "" };
            let used = shown + usize::from(!rest.is_empty());
            let gap = " ".repeat(2 * (column.shown - used) + 1);
            write!(output, "{rest}{gap}").map_err(printing)?;
            let mut text = view
                .instruction(row, layout)
                .iter()
                .map(|span: &Span<'_>| span.content.as_ref())
                .collect::<String>();
            if let Some(note) = row.instruction.cpu_note {
                text = format!("{text} ; {}", note.comment);
            }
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
        let row_start = start.get() - start.get() % HEX_ROW as u64;
        let stop = end
            .get()
            .min(row_start.saturating_add((ROWS * HEX_ROW) as u64));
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
        let wide = wide_block(editor, first, end);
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
            for index in 0..HEX_ROW {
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
