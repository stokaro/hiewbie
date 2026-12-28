//! The text of one row and what each piece of it is.

use std::borrow::Cow;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::aarch64;
use super::arm::{self, MNEMONIC_WIDTH, encoded_pc_relative, listing, resolve_pc_relative};
use super::names::{RowNames, operand_name};
use super::offsets::CodeOffsets;
use super::{address_digits, display_address, printable, wide_display_address};
use crate::analysis::{DataPlace, written_address};
use crate::formats::VirtualAddress;
use crate::instructions::spelling::{OperandKind, OperandNames, X86Spelling, hiew_raw_target};
use crate::instructions::{
    AddressOperand, DecodeMode, DecodeStatus, DecodedInstruction, OperandRole,
};
use crate::symbols::Symbol;
use crate::{CodeRow, DisplayBase};

/// Follows a key of a call or a jump through memory that opens the cell with
/// the address in Hex: the only key when the address is not known, and the
/// second one otherwise.
const ADDRESS_CELL: &str = "*";

/// What a piece of a row is. The frontend gives each kind its color.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextKind {
    Plain,
    /// The mnemonic of an instruction that ends a procedure.
    Return,
    Register,
    Number,
    /// A memory operand, which HIEW colors as one piece.
    Memory,
    Name,
    /// The characters of an immediate, or a remark about the processor.
    Comment,
    /// The `;` before a comment of the user that continues the color of
    /// [`Self::Comment`].
    CommentSign,
    /// A comment that is plain when the user gave comments no color.
    Note,
    /// The key that opens a destination.
    Key,
    /// A state that hiewbie could not find out.
    Unknown,
}

/// A piece of a row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextPart {
    pub text: Cow<'static, str>,
    pub kind: TextKind,
}

impl TextPart {
    pub fn new(text: impl Into<Cow<'static, str>>, kind: TextKind) -> Self {
        Self {
            text: text.into(),
            kind,
        }
    }

    pub fn plain(text: impl Into<Cow<'static, str>>) -> Self {
        Self::new(text, TextKind::Plain)
    }

    /// The cells of the text on a screen.
    #[must_use]
    pub fn width(&self) -> usize {
        UnicodeWidthStr::width(self.text.as_ref())
    }
}

/// How a row writes its operands and keys.
#[derive(Clone, Copy)]
pub(super) struct OperandLayout {
    /// The row shows local addresses.
    pub mapped: bool,
    pub wide_address: bool,
    pub compact: bool,
    pub text_width: usize,
    /// HIEW 8.63 removes the branch arrows such as `--↓1` while editing.
    pub branch_indicators: bool,
    /// HIEW 8.63 shows the address and the loaded value of an ARM
    /// PC-relative operand; Alt+F11 Naked keeps the encoded offset.
    pub resolve_pc_relative: bool,
    /// A branch target of an extension's decoder has the address form of the
    /// x86 and ARM rows. A small address space keeps the plugin's notation.
    pub extension_targets: bool,
    /// The row shows the name of a destination in another file. It needs no
    /// mark that says so.
    pub external_name: bool,
}

/// The addresses that a row's keys lead to, each with its key.
pub(super) fn key_destinations(row: &CodeRow) -> impl Iterator<Item = (VirtualAddress, char)> {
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

pub(super) enum OperandLabel<'a> {
    Pe(&'a Symbol),
    Ne(String),
    Virtual(&'a str),
}

pub(super) fn instruction_parts(
    row: &CodeRow,
    layout: OperandLayout,
    base: DisplayBase,
    offsets: CodeOffsets<'_>,
    operand_label: Option<OperandLabel<'_>>,
    names: &RowNames,
) -> Vec<TextPart> {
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
        let mut parts = vec![TextPart::plain(format!(
            "{state}{}",
            printable(&instruction.text)
        ))];
        if let Some((key, target)) = row.branch_label.zip(row.header_target) {
            let arrow = if target > row.offset { '↓' } else { '↑' };
            parts.push(TextPart::plain(format!(" --{arrow}")));
            parts.push(TextPart::new(key.to_string(), TextKind::Key));
        }
        append_delay_slot(&mut parts, instruction);
        return parts;
    }
    let virtual_label = |name| format!("[virtual] {}", printable(name));
    if !mode.is_some_and(DecodeMode::is_x86) {
        let mut parts = Vec::new();
        let mut loaded = None;
        if row.thumb_it_unknown {
            parts.push(TextPart::new("IT? ", TextKind::Unknown));
        }
        if is_arm(mode) {
            let (text, value) = arm_parts(row, layout, base, offsets, names);
            parts.extend(text);
            loaded = value;
        } else if !instruction.operand_spans.is_empty() {
            parts.extend(extension_parts(row, layout, base, offsets, names));
        } else if let Some(name) = &names.branch
            && let Some(target) = instruction.direct_branch
            && let Some(at) = instruction.branch_text(target.address)
        {
            let (start, end) = (&instruction.text[..at.start], &instruction.text[at.end..]);
            if mode == Some(DecodeMode::Aarch64) {
                parts.extend(aarch64::parts(start, false));
            } else {
                parts.push(TextPart::plain(printable(start)));
            }
            parts.extend(operand_name(name, TextKind::Plain));
            if !end.is_empty() {
                parts.push(TextPart::plain(printable(end)));
            }
        } else {
            // A plugin with short addresses keeps its own notation.
            let contributed = matches!(mode, Some(DecodeMode::Contributed(_)));
            let text = offsets
                .view()
                .filter(|_| layout.extension_targets || !contributed)
                .map_or(instruction.text.as_str().into(), |view| {
                    row.file_offset_operands(view, base)
                });
            if mode == Some(DecodeMode::Aarch64) {
                parts.extend(aarch64::parts(&text, instruction.return_address.is_some()));
            } else {
                parts.push(TextPart::plain(printable(&text)));
            }
            loaded = row
                .loaded_value
                .filter(|_| layout.resolve_pc_relative)
                .map(arm::loaded_text);
        }
        if let Some(OperandLabel::Virtual(name)) = operand_label {
            parts.push(TextPart::plain(" ; "));
            parts.push(TextPart::new(virtual_label(name), TextKind::Name));
        }
        append_keys(&mut parts, row, loaded, layout);
        append_delay_slot(&mut parts, instruction);
        return parts;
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
                TextPart::plain(format!("{name:<width$}")),
                TextPart::new(label, TextKind::Name),
            ];
        }
        Some(OperandLabel::Pe(symbol)) => Some(import_label(symbol)),
        Some(OperandLabel::Virtual(name)) => Some(virtual_label(name)),
        None => None,
    };
    if let Some(repeated) = spelling.repeated {
        return vec![TextPart::plain(repeated)];
    }
    let returns = spelling.ends_procedure();
    let mnemonic = if returns {
        TextKind::Return
    } else {
        TextKind::Plain
    };
    // A destination without file bytes has no `.` before its number. One with
    // a virtual address has it, even when the row itself has none.
    let virtual_target = row
        .branch_virtual_address
        .filter(|_| matches!(offsets, CodeOffsets::Virtual));
    let dotted = mapped && !row.branch_outside_file || virtual_target.is_some();
    let mut parts = vec![TextPart::new(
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
        mnemonic,
    )];
    if instruction.direct_branch.is_some()
        && let Some(label) = names.branch.as_ref().or(label.as_ref())
    {
        parts.extend(operand_name(label, TextKind::Plain));
    } else if let Some((segment, offset)) = ne_far_target(instruction, offsets) {
        let number = TextKind::Number;
        parts.extend([
            TextPart::new(format!("0{segment:02X}"), number),
            TextPart::plain(":"),
            TextPart::new(format!("0{offset:04X}"), number),
        ]);
    } else if let Some(target) = instruction.direct_branch.as_ref() {
        let file_target = offsets.branch_offset(row, target.address);
        let value = file_target.map_or_else(
            || {
                if let Some(address) = virtual_target {
                    i128::from(address.get())
                } else if row.branch_outside_file
                    && !mapped
                    && row.mapped
                    && !offsets.marks_virtual()
                {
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
                if dotted || (offsets.marks_virtual() && file_target.is_none()) {
                    '.'
                } else {
                    '0'
                },
                wide,
            ),
        };
        parts.push(TextPart::new(address, TextKind::Number));
    } else {
        // Edit has no keys, so the character comment stays.
        let literal = match row.operand {
            _ if !layout.branch_indicators => None,
            Some(AddressOperand::Literal(address)) => Some(address.get()),
            Some(AddressOperand::Indirect { .. }) => None,
            _ => row.pointer.map(|pointer| pointer.target.address.get()),
        };
        let address = data_text(row, base, offsets);
        let operand_names = OperandNames {
            slot: label.as_deref(),
            memory: names.memory.as_deref(),
            address: address.as_deref(),
            immediate: names.immediate.as_deref(),
            source: false,
            literal,
        };
        spelling.write_operands(operand_names, |kind, value| {
            let kind = match kind {
                OperandKind::Name => {
                    let bracket = parts.last().is_some_and(|part| part.text.ends_with('['));
                    let rest = if bracket {
                        TextKind::Memory
                    } else {
                        TextKind::Plain
                    };
                    parts.extend(operand_name(value, rest));
                    return;
                }
                // In 8.63 returns have plain operands, including comments.
                OperandKind::Comment if returns => TextKind::Note,
                OperandKind::Comment => TextKind::Comment,
                _ if returns => TextKind::Plain,
                OperandKind::Punctuation | OperandKind::Text => TextKind::Plain,
                OperandKind::Register => TextKind::Register,
                OperandKind::Number => TextKind::Number,
                OperandKind::Memory => TextKind::Memory,
            };
            let value = match kind {
                TextKind::Plain | TextKind::Register => printable(value),
                _ => value.to_owned(),
            };
            parts.push(TextPart::new(value, kind));
        });
    }
    append_keys(&mut parts, row, None, layout);
    parts
}

/// The segment number and offset of a far NE branch that a fixup resolves.
/// HIEW 8.63 writes them in place of the packed address.
fn ne_far_target(instruction: &DecodedInstruction, offsets: CodeOffsets<'_>) -> Option<(u64, u64)> {
    instruction.x86_far_branch?;
    let target = instruction.direct_branch?.address.get();
    matches!(offsets, CodeOffsets::Virtual).then_some((target >> 16, target & 0xffff))
}

/// Whether a decoded x86 row ends a procedure.
pub(super) fn ends_procedure(instruction: &DecodedInstruction, mode: Option<DecodeMode>) -> bool {
    instruction.status == DecodeStatus::Decoded
        && X86Spelling::new(instruction, mode).ends_procedure()
}

fn import_label(symbol: &Symbol) -> String {
    if let (Some(ordinal), Some(library)) = (symbol.ordinal, &symbol.library) {
        let stem = library
            .rsplit_once('.')
            .filter(|(_, suffix)| suffix.eq_ignore_ascii_case("dll"))
            .map_or(library.as_str(), |(stem, _)| stem);
        format!("{}.{ordinal}", printable(stem))
    } else {
        printable(&symbol.name)
    }
}

fn is_arm(mode: Option<DecodeMode>) -> bool {
    matches!(mode, Some(DecodeMode::Arm | DecodeMode::Thumb))
}

/// Put a name in place of the address `shown`, which stands alone or between
/// the brackets of a memory operand.
fn name_part(parts: &mut Vec<(String, TextKind)>, shown: &str, name: &str) {
    let bracketed = format!("[{shown}]");
    let Some(index) = parts
        .iter()
        .position(|(text, _)| text == shown || *text == bracketed)
    else {
        return;
    };
    // HIEW gives a name the color that it also uses for status registers.
    let name = (name.to_owned(), TextKind::Name);
    if parts[index].0 == bracketed {
        parts.splice(
            index..=index,
            [
                ("[".to_owned(), TextKind::Memory),
                name,
                ("]".to_owned(), TextKind::Memory),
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
    layout: OperandLayout,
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
    let outside = offsets.marks_virtual() && file_target.is_none();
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
    let wide = wide_display_address(value);
    match u64::try_from(value) {
        Ok(value) if wide => address_digits(value, true),
        _ => display_address(value, '0', wide),
    }
}

/// The place of an address in the form of a memory operand.
fn place_text(place: DataPlace, base: DisplayBase) -> String {
    match place {
        DataPlace::File(offset) => operand_number(base.apply(offset.get())),
        // The short high word leaves the end of the row on the screen in Edit.
        DataPlace::NotStored(address) => match (address.get() >> 32, address.get() as u32) {
            (0, low) => format!(".{low:08X}"),
            (high, low) => format!(".{high:X}`{low:08X}"),
        },
    }
}

/// What a memory operand shows between its brackets when the address column has
/// file offsets, and `None` when it keeps its virtual address. HIEW 8.63 adds
/// the displacement of a RIP operand to the file offset of the instruction.
pub(crate) fn data_text(
    row: &CodeRow,
    base: DisplayBase,
    offsets: CodeOffsets<'_>,
) -> Option<String> {
    Some(place_text(row.data_place(offsets.view()?)?, base))
}

/// A row of an extension's decoder in the columns and colors of an ARM row.
/// The text and its parts come from the plugin; the host checked that the
/// parts are in order and inside the text.
fn extension_parts(
    row: &CodeRow,
    layout: OperandLayout,
    base: DisplayBase,
    offsets: CodeOffsets<'_>,
    names: &RowNames,
) -> Vec<TextPart> {
    let instruction = &row.instruction;
    let characters: Vec<char> = instruction.text.chars().collect();
    let part = |start: usize, end: usize| -> String {
        characters
            .get(start..end)
            .unwrap_or_default()
            .iter()
            .collect()
    };
    let target = instruction.direct_branch.map(|target| target.address);
    let mut parts: Vec<TextPart> = Vec::new();
    let mut mnemonic = None;
    let mut done = 0;
    let mut hangs = false;
    for span in &instruction.operand_spans {
        let gap = part(done, span.start);
        // The column replaces the space after the mnemonic.
        let gap = if parts.is_empty() && mnemonic.is_some() {
            gap.trim_start_matches(' ')
        } else {
            gap.as_str()
        };
        if !gap.is_empty() {
            parts.push(TextPart::plain(printable(gap)));
        }
        let text = part(span.start, span.end);
        done = span.end;
        match span.role {
            OperandRole::Mnemonic if span.start == 0 => mnemonic = Some(printable(&text)),
            OperandRole::Mnemonic => parts.push(TextPart::plain(printable(&text))),
            OperandRole::Register => {
                parts.push(TextPart::new(printable(&text), TextKind::Register))
            }
            OperandRole::Address
                if (layout.extension_targets || names.branch.is_some())
                    && target
                        .is_some_and(|target| written_address(&text) == Some(target.get())) =>
            {
                if let Some(name) = &names.branch {
                    parts.extend(operand_name(name, TextKind::Plain));
                } else if let Some(target) = target {
                    let shown = shown_target(row, layout, base, offsets, target);
                    // HIEW aligns the digits, so the dot is in the gap.
                    hangs |= parts.is_empty() && shown.starts_with('.');
                    parts.push(TextPart::new(shown, TextKind::Number));
                }
            }
            OperandRole::Address if layout.extension_targets => {
                let place = offsets
                    .view()
                    .zip(written_address(&text))
                    .map(|(view, address)| row.address_place(view, VirtualAddress::new(address)));
                let shown = place.map_or_else(|| printable(&text), |place| place_text(place, base));
                parts.push(TextPart::new(shown, TextKind::Number));
            }
            OperandRole::Immediate | OperandRole::Address => {
                parts.push(TextPart::new(printable(&text), TextKind::Number));
            }
        }
    }
    let rest = part(done, characters.len());
    let rest = if parts.is_empty() && mnemonic.is_some() {
        rest.trim_start_matches(' ')
    } else {
        rest.as_str()
    };
    if !rest.is_empty() {
        parts.push(TextPart::plain(printable(rest)));
    }
    if let Some(mnemonic) = mnemonic {
        let column = if parts.is_empty() {
            mnemonic
        } else if layout.compact || instruction.cpu_note.is_some() {
            format!("{mnemonic} ")
        } else {
            let width = (MNEMONIC_WIDTH - usize::from(hangs)).max(mnemonic.len() + 1);
            format!("{mnemonic:<width$}")
        };
        parts.insert(0, TextPart::plain(column));
    }
    parts
}

/// A row with a CPU note is written without columns, so that the note fits.
/// Move its operands back to HIEW's column where `free` cells allow it.
pub(super) fn align_arm_operands(row: &CodeRow, parts: &mut [TextPart], free: usize) -> usize {
    let mnemonic = parts.get_mut(usize::from(row.thumb_it_unknown));
    let Some(mnemonic) = mnemonic.filter(|part| part.text.ends_with(' ')) else {
        return 0;
    };
    let missing = MNEMONIC_WIDTH.saturating_sub(mnemonic.width());
    if !is_arm(row.mode) || row.instruction.direct_branch.is_some() || missing > free {
        return 0;
    }
    mnemonic.text.to_mut().push_str(&" ".repeat(missing));
    missing
}

/// An A32 or Thumb row in HIEW's spelling, and the value that a literal load
/// reads. A direct branch target shows a zero and eight digits, after `.` when
/// mapped, whatever its value.
fn arm_parts(
    row: &CodeRow,
    layout: OperandLayout,
    base: DisplayBase,
    offsets: CodeOffsets<'_>,
    names: &RowNames,
) -> (Vec<TextPart>, Option<String>) {
    let instruction = &row.instruction;
    let shown_data = |operand: AddressOperand| {
        data_text(row, base, offsets)
            .unwrap_or_else(|| operand_number(i128::from(operand.address().get())))
    };
    let target = instruction.direct_branch.map(|target| target.address);
    let target = target.or(row.map_branch).map(|address| {
        let shown = shown_target(row, layout, base, offsets, address);
        (address.get(), shown)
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
    let mnemonic = printable(&row_listing.mnemonic);
    let mut parts = vec![TextPart::plain(if row_listing.parts.is_empty() {
        mnemonic
    } else if layout.compact || instruction.cpu_note.is_some() {
        format!("{mnemonic} ")
    } else {
        let width = MNEMONIC_WIDTH - usize::from(row_listing.hangs);
        let width = width.max(mnemonic.len() + 1);
        format!("{mnemonic:<width$}")
    })];
    for (text, part) in row_listing.parts {
        let text = printable(&text);
        // A name that is cut has a mark of another color.
        if part == TextKind::Name {
            parts.extend(operand_name(&text, TextKind::Plain));
        } else {
            parts.push(TextPart::new(text, part));
        }
    }
    if let Some(note) = row_listing.note {
        parts.push(TextPart::plain(" ; "));
        parts.push(TextPart::new(printable(&note), TextKind::Note));
    }
    (parts, loaded)
}

/// Say when the instruction runs that stands behind a branch with a delay slot.
fn append_delay_slot(parts: &mut Vec<TextPart>, instruction: &DecodedInstruction) {
    if let Some(slot) = instruction.delay_slot {
        parts.extend([
            TextPart::plain(" ; "),
            TextPart::new(slot.comment(), TextKind::Comment),
        ]);
    }
}

/// Add the keys of the row, each behind its own address: the key of the operand
/// and, behind the value that a literal load reads, the key of that value. In a
/// row that is too long the character comment is left out, the gap behind the
/// mnemonic shrinks for a number, the value is cut and then the operand, and the
/// keys stay.
/// HIEW 8.63 has no keys in edit, and there the right edge cuts the row without
/// a mark.
fn append_keys(
    parts: &mut Vec<TextPart>,
    row: &CodeRow,
    loaded: Option<String>,
    layout: OperandLayout,
) {
    // HIEW 8.63 points a branch to its own address up.
    let source = row.instruction.address;
    let indicator = |label: char, address: VirtualAddress| {
        let arrow = if address <= source { '↑' } else { '↓' };
        [
            TextPart::plain(format!(" --{arrow}")),
            TextPart::new(label.to_string(), TextKind::Key),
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
                first.push(TextPart::plain(ADDRESS_CELL));
            }
            // A load that reads an address has a second key for it, and a
            // branch through a cell has one for the cell.
            if let Some(pointer) = row.pointer
                && let Some(label) = pointer.label
            {
                second.extend(indicator(label, pointer.target.address));
                if row.pointer_opens_address_cell() {
                    second.push(TextPart::plain(ADDRESS_CELL));
                }
            }
        } else if row.branch_label.is_none() && row.branch_outside_file && !layout.external_name {
            first.push(TextPart::plain(" --X"));
        }
    }
    let mut value = loaded.map(TextPart::plain).into_iter().collect::<Vec<_>>();
    // The right edge cuts a row in edit, as in HIEW.
    if layout.branch_indicators {
        let cells = |parts: &[TextPart]| parts.iter().map(TextPart::width).sum::<usize>();
        let width = layout
            .text_width
            .saturating_sub(cells(&first) + cells(&second));
        // The comment about the characters of a number gives way first. A `…`
        // in its place would look like missing digits.
        if cells(parts) > width
            && let [.., sign, comment] = &parts[..]
            && sign.text == " ;"
            && comment.kind == TextKind::Comment
        {
            parts.truncate(parts.len() - 2);
        }
        // A shorter name still says what it is. A shorter number does not.
        if !parts.iter().any(|part| part.kind == TextKind::Name) {
            let excess = (cells(parts) + cells(&value)).saturating_sub(width);
            shrink_gap(parts, excess);
        }
        let room = width.saturating_sub(cells(parts));
        if room < cells(&value) {
            // A few digits say nothing.
            if room < 6 {
                value.clear();
            }
            fit_operand(&mut value, room);
        }
        fit_operand(parts, width);
    }
    parts.extend(first);
    parts.extend(value);
    parts.extend(second);
}

/// Take up to `excess` spaces from the gap behind the mnemonic and leave one.
/// The other rows keep their columns.
fn shrink_gap(parts: &mut [TextPart], excess: usize) {
    for part in parts {
        let Some(gap) = part.text.find("  ") else {
            continue;
        };
        let spaces = part.text[gap..].bytes().take_while(|&byte| byte == b' ');
        let removed = excess.min(spaces.count() - 1);
        part.text.to_mut().drain(gap..gap + removed);
        return;
    }
}

/// Cut the text to `width` cells and mark the cut. Never split a wide or
/// combining character.
fn fit_operand(parts: &mut Vec<TextPart>, width: usize) {
    if parts.iter().map(TextPart::width).sum::<usize>() <= width {
        return;
    }
    let mut remaining = width.saturating_sub(1);
    for (index, span) in parts.iter_mut().enumerate() {
        let cells = span.width();
        if cells <= remaining {
            remaining -= cells;
            continue;
        }
        let mut end = 0;
        for grapheme in span.text.graphemes(true) {
            let cells = UnicodeWidthStr::width(grapheme);
            if cells > remaining {
                break;
            }
            remaining -= cells;
            end += grapheme.len();
        }
        span.text.to_mut().truncate(end);
        parts.truncate(index + 1);
        parts.push(TextPart::plain("…"));
        break;
    }
}
