//! Where Decode shows names in place of addresses, after HIEW 8.63.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::printable;
use super::text::{TextKind, TextPart};
use crate::formats::VirtualAddress;
use crate::instructions::{AddressOperand, DecodeMode};
use crate::{CodeName, CodeNameSource, CodeNames, CodeRow};

/// The cells of a name in an operand. A longer one ends with `→`.
const OPERAND_CELLS: usize = 24;

/// The longest start of `text` that fits in `cells` cells.
fn leading(text: &str, cells: usize) -> &str {
    let mut used = 0;
    let end = text
        .graphemes(true)
        .take_while(|grapheme| {
            used += UnicodeWidthStr::width(*grapheme);
            used <= cells
        })
        .map(str::len)
        .sum();
    &text[..end]
}

/// `text` in at most `cells` cells, with `→` in the last one when it is cut.
fn cut_name(text: &str, cells: usize) -> String {
    if UnicodeWidthStr::width(text) <= cells {
        text.to_owned()
    } else {
        format!("{}→", leading(text, cells.saturating_sub(1)))
    }
}

/// A name in an operand. The arrow of a cut name is of the kind `rest`, like the
/// text around it.
pub(super) fn operand_name(text: &str, rest: TextKind) -> Vec<TextPart> {
    match text.strip_suffix('→') {
        Some(start) => vec![
            TextPart::new(start.to_owned(), TextKind::Name),
            TextPart::new("→", rest),
        ],
        None => vec![TextPart::new(text.to_owned(), TextKind::Name)],
    }
}

/// The name at the start of a row in at most `cells` cells, and the mark in
/// its last cell: a colon, or `→` in place of the rest of the name.
pub fn row_label(name: &str, cells: usize) -> (&str, char) {
    if UnicodeWidthStr::width(name) < cells {
        (name, ':')
    } else {
        (leading(name, cells.saturating_sub(1)), '→')
    }
}

/// The view that decides which operands take a name.
#[derive(Clone, Copy)]
pub(super) struct NameView {
    /// Alt+F11 has not hidden the names.
    pub symbolic: bool,
    pub editing: bool,
    /// The address column shows file offsets, with or without a base.
    pub file_offsets: bool,
    pub based: bool,
    /// Do not cut a name that is longer than its column.
    pub whole: bool,
}

/// The names in the operands of one row, ready for display.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct RowNames {
    pub branch: Option<String>,
    pub memory: Option<String>,
    pub immediate: Option<String>,
}

impl RowNames {
    pub(super) fn new(row: &CodeRow, names: &CodeNames, view: NameView) -> Self {
        let instruction = &row.instruction;
        let x86 = row.mode.is_some_and(DecodeMode::is_x86);
        let long_mode = row.mode == Some(DecodeMode::X86_64);
        let shows_offsets = view.editing || view.file_offsets;
        let short_names = view.editing || (view.file_offsets && !view.based);
        let cells = if view.whole {
            usize::MAX
        } else {
            OPERAND_CELLS
        };
        let cut = |name: &CodeName| cut_name(&printable(&name.text), cells);
        // HIEW 8.63 names data operands only for the user. Since 8.66 exported
        // data has a name here too. The address of a function keeps its number.
        let data = |address: VirtualAddress| {
            names
                .at_data(address)
                .filter(|name| !matches!(name.source, CodeNameSource::Export { data: false }))
                .map(cut)
        };
        let branch = instruction.direct_branch.and_then(|target| {
            // The linker replaces the number, so the name is all there is.
            if view.symbolic
                && let Some(name) = &row.external_branch
            {
                return Some(name.to_string());
            }
            let name = names.at_address(target.address)?;
            let symbol = name.source.is_symbol();
            let export = symbol || matches!(name.source, CodeNameSource::Export { .. });
            // A near branch shows the whole name of an export or a symbol, and
            // the screen edge cuts it. HIEW reads no Mach-O file for ARM64, and
            // a call there shows the name too.
            let near = if x86 {
                instruction.x86_immediate_bytes == 4
            } else {
                symbol
            };
            if export && !view.editing && near {
                return Some(printable(&name.text));
            }
            // The default view keeps the number of a short or ARM branch.
            (!export || short_names).then(|| cut(name))
        });
        // An operand that counts from the instruction shows its file offset
        // in these views, so the address has no name there.
        let relative = !x86 || instruction.x86_rip_relative;
        let memory = match instruction.address_operand {
            Some(
                AddressOperand::Memory(address) | AddressOperand::Indirect { slot: address, .. },
            ) => (!relative || !shows_offsets).then_some(address),
            _ => instruction.x86_address_displacement,
        }
        .and_then(data);
        let literal = match instruction.address_operand {
            Some(AddressOperand::Literal(address)) => Some(address),
            _ => None,
        };
        let immediate = instruction
            .x86_address_immediate
            .or(literal)
            .filter(|_| {
                if x86 {
                    !(view.editing && long_mode)
                } else {
                    !shows_offsets
                }
            })
            // HIEW 8.63 keeps the number of an immediate in a Mach-O file. It
            // can be a plain constant.
            .filter(|&address| {
                names
                    .at_address(address)
                    .is_none_or(|name| !name.source.is_symbol())
            })
            .and_then(data);
        Self {
            branch,
            memory,
            immediate,
        }
    }
}
