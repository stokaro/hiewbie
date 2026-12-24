//! Where Decode shows names in place of addresses, after HIEW 8.63.

use hiewbie_core::formats::VirtualAddress;
use hiewbie_core::instructions::{AddressOperand, DecodeMode};
use hiewbie_core::{CodeName, CodeNameSource, CodeNames, CodeRow};
use ratatui::style::Style;
use ratatui::text::Span;

use super::escaped_text;

/// The cells of a name in an operand. A longer one ends with `→`.
const OPERAND_CELLS: usize = 24;

/// The longest start of `text` that fits in `cells` cells.
fn leading(text: &str, cells: usize) -> &str {
    use unicode_segmentation::UnicodeSegmentation;

    let mut used = 0;
    let end = text
        .graphemes(true)
        .take_while(|grapheme| {
            used += Span::raw(*grapheme).width();
            used <= cells
        })
        .map(str::len)
        .sum();
    &text[..end]
}

/// `text` in at most `cells` cells, with `→` in the last one when it is cut.
fn cut_name(text: &str, cells: usize) -> String {
    if Span::raw(text).width() <= cells {
        text.to_owned()
    } else {
        format!("{}→", leading(text, cells.saturating_sub(1)))
    }
}

/// A name in an operand. The arrow of a cut name has the color `rest` of the
/// text around it.
pub(super) fn operand_name(text: &str, name: Style, rest: Style) -> Vec<Span<'static>> {
    match text.strip_suffix('→') {
        Some(start) => vec![
            Span::styled(start.to_owned(), name),
            Span::styled("→", rest),
        ],
        None => vec![Span::styled(text.to_owned(), name)],
    }
}

/// The name at the start of a row in at most `cells` cells, and the mark in
/// its last cell: a colon, or `→` in place of the rest of the name.
pub(super) fn row_label(name: &str, cells: usize) -> (&str, char) {
    if Span::raw(name).width() < cells {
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
        let cut = |name: &CodeName| cut_name(&escaped_text(&name.text), OPERAND_CELLS);
        // HIEW 8.63 names data operands only for the user. Since 8.66 exported
        // data has a name here too. The address of a function keeps its number.
        let data = |address: VirtualAddress| {
            names
                .at_address(address)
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
            let export = matches!(name.source, CodeNameSource::Export { .. });
            // A near branch shows the whole name of an export, and the screen
            // edge cuts it.
            if export && !view.editing && x86 && instruction.x86_immediate_bytes == 4 {
                return Some(escaped_text(&name.text));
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
            .and_then(data);
        Self {
            branch,
            memory,
            immediate,
        }
    }
}
