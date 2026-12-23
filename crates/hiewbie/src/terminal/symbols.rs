//! The symbol lists: the PE import and export lists of HIEW 8.63, and
//! hiewbie's list of every parsed symbol in the same frame.

use hiewbie_core::formats::{AddressError, BinaryFormat, Executable, VirtualAddress};
use hiewbie_core::symbols::{
    PeExportEntry, PeImportDescriptor, PeImportKind, Symbol, SymbolTable, SymbolTarget,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::analysis::AnalysisDialog;
use super::list_scroll::ListScroll;
use super::pe_exports::ExportList;
use super::pe_imports::{self, ImportList, MaskField};
use super::portable_header::{titled, wide_hex};
use super::render::{FOCUSED_ROW, HEADER, list_surface, popup};
use super::symbol_info::SymbolInfo;
use super::{ByteSource, Ui, escaped_text};

/// HIEW cuts a longer DLL name in the import list.
const DLL_WIDTH: usize = 24;
/// The shortest name column of the DLL windows.
const PICKER_WIDTH: usize = 12;

#[derive(Clone, Copy)]
pub(super) struct PeImportPicker {
    pub kind: PeImportKind,
    pub selected: usize,
}

impl PeImportPicker {
    /// The descriptors of this kind, sorted by name as in HIEW.
    pub fn entries(self, table: &SymbolTable) -> Vec<(usize, &PeImportDescriptor)> {
        let mut entries: Vec<_> = table
            .pe_import_descriptors()
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.kind == self.kind)
            .collect();
        entries.sort_by(|(_, left), (_, right)| pe_imports::compare_names(&left.name, &right.name));
        entries
    }
}

impl<S: ByteSource> Ui<S> {
    pub(super) fn symbol_rows<'a>(
        table: &'a SymbolTable,
        dialog: &'a AnalysisDialog,
    ) -> impl Iterator<Item = (usize, &'a Symbol)> {
        let kind = dialog.page.symbol_kind();
        let ordinary = (dialog.pe_imports.is_none() && dialog.pe_exports.is_none()).then(|| {
            table
                .entries
                .iter()
                .enumerate()
                .filter(move |(_, symbol)| symbol.kind.matches_view(kind))
        });
        ordinary
            .into_iter()
            .flatten()
            .chain(dialog.pe_imports.iter().flat_map(|list| list.rows(table)))
            .chain(dialog.pe_exports.iter().flat_map(|list| list.rows(table)))
    }

    pub(super) fn symbol_index(&self, dialog: &AnalysisDialog) -> Option<usize> {
        Self::symbol_rows(self.editor.symbols()?, dialog)
            .nth(dialog.selected)
            .map(|(index, _)| index)
    }

    /// Why the symbols of the file cannot be read.
    pub(super) fn symbol_load_problem(&self) -> &str {
        self.editor
            .symbol_problem()
            .unwrap_or("Symbol inspection is unavailable")
    }

    /// Draw the symbol page and return the message for the status row: why
    /// there is no list, or why it is empty.
    pub(super) fn render_symbol_dialog(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        dialog: &AnalysisDialog,
    ) -> Option<String> {
        let Some(table) = self.editor.symbols() else {
            full_surface(frame, area, Line::default(), Line::default());
            return Some(self.symbol_load_problem().to_owned());
        };
        let image = self.editor.executable()?;
        let (rows, masked) = if let Some(list) = &dialog.pe_imports {
            let rows = render_imports(frame, area, table, list, dialog);
            (rows, list.is_masked())
        } else if let Some(list) = &dialog.pe_exports {
            let rows = render_exports(frame, area, image, table, list, dialog);
            (rows, list.mask() != "*")
        } else {
            (render_symbols(frame, area, table, dialog), false)
        };
        if let Some(selected) = dialog.coff_auxiliary
            && let Some(index) = self.symbol_index(dialog)
        {
            let rows = table.coff_auxiliaries(index);
            let names: Vec<String> = rows
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    format!(
                        "{}  FO {:X}+{:X}  {}",
                        index + 1,
                        row.record.offset.get(),
                        row.record.len,
                        escaped_text(&row.detail)
                    )
                })
                .collect();
            let title = " COFF auxiliary ";
            render_window(frame, area, title, &names, selected, &dialog.nested_scroll);
        }
        if let Some(picker) = dialog.pe_import_picker {
            let entries = picker.entries(table);
            let names: Vec<String> = entries
                .iter()
                .map(|(_, descriptor)| escaped_text(&descriptor.name))
                .collect();
            let title = match picker.kind {
                PeImportKind::Ordinary => " Import DLLs ",
                PeImportKind::Delay => " Delay DLLs ",
            };
            let selected = picker.selected;
            render_window(frame, area, title, &names, selected, &dialog.nested_scroll);
        }
        let caret = dialog.help.is_none();
        if let Some(list) = &dialog.pe_imports {
            list.render_filter(frame, area, caret);
        }
        if let Some(list) = &dialog.pe_exports {
            list.render_filter(frame, area, caret);
        }
        if let Some(info) = &dialog.symbol_info {
            info.render(frame, area);
        }
        // A mask that matches nothing needs no reason.
        (rows == 0 && !masked).then(|| {
            table
                .empty_list_note(dialog.page.symbol_kind())
                .map_or_else(
                    || "The parsed tables have no entries".to_owned(),
                    |note| format!("No entries. {note}"),
                )
        })
    }

    /// The `Info` window of the selected row, or of the window over the list.
    pub(super) fn symbol_info(&self, dialog: &AnalysisDialog) -> Option<SymbolInfo> {
        let table = self.editor.symbols()?;
        if let Some(picker) = dialog.pe_import_picker {
            let entries = picker.entries(table);
            let (_, descriptor) = entries.get(picker.selected)?;
            return Some(SymbolInfo::descriptor(table, descriptor));
        }
        let index = self.symbol_index(dialog)?;
        match dialog.coff_auxiliary {
            Some(row) => table
                .coff_auxiliaries(index)
                .get(row)
                .map(SymbolInfo::auxiliary),
            None => Some(SymbolInfo::symbol(table, index)),
        }
    }
}

/// The frame of the HIEW 8.63 import and export lists. It keeps two rows and
/// four columns of the screen free on each side.
pub(super) fn full_surface(
    frame: &mut Frame<'_>,
    area: Rect,
    title: Line<'_>,
    footer: Line<'_>,
) -> Rect {
    let outer = popup(
        area,
        area.width.saturating_sub(8),
        area.height.saturating_sub(4),
    );
    list_surface(frame, area, outer, title, footer)
}

/// Draw the visible rows. `text` gives the text of a row by its position.
pub(super) fn render_rows(
    frame: &mut Frame<'_>,
    body: Rect,
    first: usize,
    selected: usize,
    count: usize,
    text: impl Fn(usize) -> String,
) {
    for (line, row) in (first..count).take(usize::from(body.height)).enumerate() {
        let style = if row == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        frame.render_widget(
            Paragraph::new(text(row)).style(style),
            Rect::new(body.x, body.y + line as u16, body.width, 1),
        );
    }
}

/// HIEW marks a cut name with an arrow in the last column.
pub(super) fn arrowed(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    text.chars()
        .take(width.saturating_sub(1))
        .chain(std::iter::once('→'))
        .collect()
}

fn render_imports(
    frame: &mut Frame<'_>,
    area: Rect,
    table: &SymbolTable,
    list: &ImportList,
    dialog: &AnalysisDialog,
) -> usize {
    let border = |field| Line::from(escaped_text(list.mask(table, field))).centered();
    let body = full_surface(frame, area, border(MaskField::Dll), border(MaskField::Name));
    let width = usize::from(body.width);
    let dll_width = table
        .pe_import_descriptors()
        .iter()
        .map(|descriptor| escaped_text(&descriptor.name).chars().count())
        .max()
        .unwrap_or_default()
        .min(DLL_WIDTH);
    // Five digits, a blank and the separator.
    let name_width = width.saturating_sub(dll_width + 7);
    let rows: Vec<(usize, &Symbol)> = list.rows(table).collect();
    let first = dialog
        .scroll
        .show(dialog.selected, usize::from(body.height), rows.len());
    render_rows(frame, body, first, dialog.selected, rows.len(), |row| {
        let (index, symbol) = rows[row];
        let (number, name) = pe_imports::label(table, index);
        let number = number.map_or_else(String::new, |number| number.to_string());
        let name = arrowed(&escaped_text(name), name_width);
        let library: String = escaped_text(MaskField::Dll.value(symbol))
            .chars()
            .take(dll_width)
            .collect();
        let separator = match table.pe_import_descriptor(index) {
            Some(descriptor) if descriptor.kind == PeImportKind::Delay => '║',
            _ => '│',
        };
        format!("{number:>5} {name:<name_width$}{separator}{library:>dll_width$}")
    });
    rows.len()
}

fn render_exports(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    table: &SymbolTable,
    list: &ExportList,
    dialog: &AnalysisDialog,
) -> usize {
    let mask = Line::from(escaped_text(list.mask())).centered();
    let body = full_surface(frame, area, Line::default(), mask);
    let width = usize::from(body.width);
    let base = image.image_base.map_or(0, |base| base.get());
    let wide = image.format == BinaryFormat::Pe64;
    let rows: Vec<(&PeExportEntry, &Symbol)> = list.entries(table).collect();
    let text = |row: usize| {
        let (entry, symbol) = rows[row];
        // HIEW 8.63 fills the address of an export without file bytes with F.
        // Info keeps the stored address.
        let address = VirtualAddress::new(base.wrapping_add(entry.rva.get()));
        let address = match image.va_to_file(address) {
            Ok(_) | Err(AddressError::Ambiguous) => address.get(),
            Err(_) => u64::MAX,
        };
        let address = if wide {
            wide_hex(address)
        } else {
            format!("{:08X}", address as u32)
        };
        let name = if entry.has_name {
            escaped_text(&list.shown(&symbol.name))
        } else {
            String::new()
        };
        let ordinal = symbol.ordinal.unwrap_or_default();
        match &entry.forwarder {
            Some(forwarder) => {
                let forwarder = escaped_text(forwarder);
                format!("{ordinal:>5}= .{address} {name} = {forwarder}")
            }
            None => format!("{ordinal:>5}  .{address} {name}"),
        }
    };
    let first = dialog
        .scroll
        .show(dialog.selected, usize::from(body.height), rows.len());
    render_rows(frame, body, first, dialog.selected, rows.len(), |row| {
        arrowed(&text(row), width)
    });
    rows.len()
}

/// Every parsed symbol of a kind, in the frame of the import list.
fn render_symbols(
    frame: &mut Frame<'_>,
    area: Rect,
    table: &SymbolTable,
    dialog: &AnalysisDialog,
) -> usize {
    // The target column fits a slot address of nine digits.
    const TARGET: usize = 18;
    const NAME: usize = 6 + 11 + TARGET;
    let kind = dialog.page.symbol_kind();
    let rows: Vec<(usize, &Symbol)> = table
        .entries
        .iter()
        .enumerate()
        .filter(|(_, symbol)| symbol.kind.matches_view(kind))
        .collect();
    let labels = [(3, "Num"), (7, "Kind"), (18, "Target"), (NAME + 1, "Name")];
    let frame_width = area.width.saturating_sub(12);
    let mut count = format!("═ {} symbols ", rows.len());
    if let Some(note) = table.coverage_note() {
        count.push_str(&format!("═ {} ", escaped_text(note)));
    }
    let count = arrowed(&count, usize::from(frame_width.saturating_sub(2)));
    let body = full_surface(
        frame,
        area,
        Line::from(titled(frame_width, &labels)),
        Line::from(count),
    );
    let width = usize::from(body.width);
    let name = |symbol: &Symbol| {
        let library = symbol
            .library
            .as_ref()
            .map_or_else(String::new, |library| format!("{library}!"));
        escaped_text(&format!("{library}{}", symbol.name))
    };
    let text = |row: usize| {
        let (index, symbol) = rows[row];
        let kind = symbol.kind.to_string();
        let target = target_text(symbol.target);
        format!("{index:>5} {kind:<10} {target:<TARGET$}{}", name(symbol))
    };
    let first = dialog
        .scroll
        .show(dialog.selected, usize::from(body.height), rows.len());
    render_rows(frame, body, first, dialog.selected, rows.len(), |row| {
        arrowed(&text(row), width)
    });
    rows.len()
}

pub(super) fn target_text(target: SymbolTarget) -> String {
    match target {
        SymbolTarget::Virtual(address) | SymbolTarget::State { address, .. } => {
            format!("VA {:X}", address.get())
        }
        SymbolTarget::Arm(address) => format!("ARM VA {:X}", address.get()),
        SymbolTarget::Thumb(address) => format!("Thumb VA {:X}", address.get()),
        SymbolTarget::ArmFile(offset) => format!("ARM FO {:X}", offset.get()),
        SymbolTarget::ThumbFile(offset) => format!("Thumb FO {:X}", offset.get()),
        SymbolTarget::File(offset) | SymbolTarget::StateFile { offset, .. } => {
            format!("FO {:X}", offset.get())
        }
        SymbolTarget::ImportSlot(address) => format!("slot VA {:X}", address.get()),
        SymbolTarget::PeExportForwarder(source) => {
            format!("forwarder FO {:X}", source.offset.get())
        }
        SymbolTarget::Unavailable => "no target".to_owned(),
    }
}

/// A small HIEW window over a list, as high as the list and as wide as its
/// longest name.
fn render_window(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    names: &[String],
    selected: usize,
    scroll: &ListScroll,
) {
    let longest = names.iter().map(|name| name.chars().count()).max();
    let width = longest.unwrap_or_default().max(PICKER_WIDTH);
    let outer = popup(
        area,
        u16::try_from(width + 12).unwrap_or(u16::MAX),
        area.height.saturating_sub(4),
    );
    let body = list_surface(
        frame,
        area,
        outer,
        Line::from(title.to_owned()).centered(),
        Line::default(),
    );
    let first = scroll.show(selected, usize::from(body.height), names.len());
    let width = usize::from(body.width).saturating_sub(4);
    render_rows(frame, body, first, selected, names.len(), |row| {
        format!("    {}", arrowed(&names[row], width))
    });
}
