//! Display parsed names without treating unresolved imports as executable targets.

use hiewbie_core::symbols::{
    CoffAuxiliary, PeImportDescriptor, PeImportKind, Symbol, SymbolTable, SymbolTarget,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::analysis::{AnalysisDialog, AnalysisPage};
use super::render::{PANEL, dialog_surface};
use super::{ByteSource, Ui, escaped_text};

#[derive(Clone, Copy)]
pub(super) struct PeImportPicker {
    pub kind: PeImportKind,
    pub selected: usize,
}

impl PeImportPicker {
    pub fn entries(
        self,
        table: &SymbolTable,
    ) -> impl Iterator<Item = (usize, &PeImportDescriptor)> {
        table
            .pe_import_descriptors()
            .iter()
            .enumerate()
            .filter(move |(_, entry)| entry.kind == self.kind)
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

    pub(super) fn render_symbol_dialog(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        dialog: &AnalysisDialog,
    ) {
        if let Some(selected) = dialog.coff_auxiliary
            && let Some(table) = self.editor.symbols()
            && let Some(index) = self.symbol_index(dialog)
        {
            render_coff_auxiliaries(
                frame,
                area,
                &table.entries[index].name,
                table.coff_auxiliaries(index),
                selected,
                dialog.detail_scroll,
            );
            return;
        }
        let title = match dialog.page {
            AnalysisPage::Imports => " Parsed imports ",
            AnalysisPage::Exports => " Parsed exports ",
            _ => " Parsed symbols ",
        };
        let content = dialog_surface(frame, area, 110, 23, title, PANEL);
        let actions = if dialog.page == AnalysisPage::Imports
            && self
                .editor
                .executable()
                .is_some_and(super::pe_header::is_pe)
        {
            "F3 ordinal / F4 name / F5 DLL / F7 DLLs / F8 delay / F9-F10 masks"
        } else if dialog.pe_exports.is_some() {
            "F2 ordinal / F3 address / F4 name / F9 filter"
        } else {
            "F7 imports / F9 exports / N symbols / F8 headers"
        };
        let navigation = if dialog.pe_imports.is_some() {
            "Enter reference / J slot / R record / Esc header"
        } else {
            "Enter target / R metadata record / Esc close"
        };
        let mut lines = vec![Line::raw(actions), Line::raw(navigation)];
        if let Some(table) = self.editor.symbols() {
            let count = Self::symbol_rows(table, dialog).count();
            if let Some(list) = &dialog.pe_imports {
                let mut summary = list
                    .library()
                    .and_then(|index| table.pe_import_descriptors().get(index))
                    .map_or_else(
                        || format!("{count} parsed entries"),
                        |descriptor| {
                            format!("{} | {count} entries", escaped_text(&descriptor.name))
                        },
                    );
                for (field, mask) in list.active_masks() {
                    use std::fmt::Write as _;
                    let _ = write!(summary, " | {} mask {}", field.label(), escaped_text(mask));
                }
                lines.push(Line::raw(summary));
            } else if let Some(list) = &dialog.pe_exports {
                lines.push(Line::raw(format!(
                    "{count} parsed entries | Mask {}",
                    escaped_text(list.mask()),
                )));
            } else {
                lines.push(Line::raw(format!(
                    "{count} parsed entries | {} coverage notes | generation {}",
                    table.notes.len(),
                    table.generation
                )));
            }
            // Keep the selected name visible in a short terminal. Lower-priority
            // details/coverage lines may clip, but never the whole selectable list.
            let visible = content.height.saturating_sub(7).max(1) as usize;
            let start = dialog.selected.saturating_sub(visible.saturating_sub(1));
            for (position, (index, symbol)) in Self::symbol_rows(table, dialog)
                .enumerate()
                .skip(start)
                .take(visible)
            {
                let target = match symbol.target {
                    SymbolTarget::Virtual(address) => format!("VA {:X}", address.get()),
                    SymbolTarget::Arm(address) => format!("ARM VA {:X}", address.get()),
                    SymbolTarget::Thumb(address) => format!("Thumb VA {:X}", address.get()),
                    SymbolTarget::ArmFile(offset) => format!("ARM FO {:X}", offset.get()),
                    SymbolTarget::ThumbFile(offset) => format!("Thumb FO {:X}", offset.get()),
                    SymbolTarget::File(offset) => format!("FO {:X}", offset.get()),
                    SymbolTarget::ImportSlot(address) => format!("slot VA {:X}", address.get()),
                    SymbolTarget::PeExportForwarder(source) => {
                        format!("forwarder FO {:X}", source.offset.get())
                    }
                    SymbolTarget::Unavailable => "no target".to_owned(),
                };
                let library = symbol
                    .library
                    .as_ref()
                    .map_or_else(String::new, |library| format!("{}!", escaped_text(library)));
                let text = if dialog.pe_exports.is_some()
                    && let Ok(position) = table
                        .pe_exports()
                        .binary_search_by_key(&index, |entry| entry.symbol_index)
                {
                    let entry = &table.pe_exports()[position];
                    let ordinal = symbol.ordinal.unwrap_or_default();
                    let name = escaped_text(&symbol.name);
                    if let Some(forwarder) = &entry.forwarder {
                        format!(
                            "  {ordinal:>5}  {target}  {name} = {}",
                            escaped_text(forwarder)
                        )
                    } else {
                        format!("  {ordinal:>5}  {target}  {name}")
                    }
                } else {
                    format!(
                        "{index:>4} {} {target} {library}{}",
                        symbol.kind,
                        escaped_text(&symbol.name),
                    )
                };
                let style = if position == dialog.selected {
                    Style::new().fg(Color::Black).bg(Color::Yellow)
                } else {
                    PANEL
                };
                lines.push(Line::styled(text, style));
            }
            if count == 0 {
                let message = if dialog
                    .pe_exports
                    .as_ref()
                    .is_some_and(|list| list.mask() != "*")
                {
                    "<no export matches>"
                } else if dialog
                    .pe_imports
                    .as_ref()
                    .is_some_and(|list| list.active_masks().next().is_some())
                {
                    "<no import matches>"
                } else {
                    "<no entries in the parsed tables>"
                };
                lines.push(Line::raw(message));
            }
            if let Some(index) = self.symbol_index(dialog) {
                if table.logical_record(index).is_some() || table.logical_target(index).is_some() {
                    lines[1] =
                        Line::raw("D logical target / Shift+D logical source / R raw source");
                }
                if !table.coff_auxiliaries(index).is_empty() {
                    lines[1] = Line::raw(
                        "Enter target / R metadata record / A COFF auxiliary / Esc close",
                    );
                }
                let symbol = &table.entries[index];
                if matches!(symbol.target, SymbolTarget::PeExportForwarder(_)) {
                    lines[1] = Line::raw(
                        "Enter forwarder string in Hex / R export table entry / Esc close",
                    );
                }
                lines.push(Line::raw(format!(
                    "Record FO {:X}+{:X}; {}",
                    symbol.record.offset.get(),
                    symbol.record.len,
                    escaped_text(&symbol.detail)
                )));
            }
            if let Some(note) = table.notes.first() {
                lines.push(Line::raw(format!("Coverage: {}", escaped_text(note))));
                if table.notes.len() > 1 {
                    lines.push(Line::raw("Use --symbols to print every coverage note."));
                }
            }
        } else {
            lines.push(Line::raw(
                "<symbol inspection unavailable; raw/header/Code access remains>",
            ));
            if let Some(problem) = self.editor.symbol_problem() {
                lines.push(Line::raw(escaped_text(problem)));
            }
        }
        frame.render_widget(Paragraph::new(lines).style(PANEL), content);
        if let Some(picker) = dialog.pe_import_picker {
            render_pe_import_picker(frame, area, picker, self.editor.symbols());
        }
        if let Some(list) = &dialog.pe_imports {
            list.render_filter(frame, area, dialog.help.is_none());
        }
        if let Some(list) = &dialog.pe_exports {
            list.render_filter(frame, area, dialog.help.is_none());
        }
    }
}

fn render_pe_import_picker(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: PeImportPicker,
    table: Option<&SymbolTable>,
) {
    let title = match picker.kind {
        PeImportKind::Ordinary => " Import DLLs ",
        PeImportKind::Delay => " Delay DLLs ",
    };
    let content = dialog_surface(frame, area, 68, 16, title, PANEL);
    let mut lines = vec![Line::raw("Enter filter / R descriptor / Esc imports")];
    let visible = usize::from(content.height.saturating_sub(1)).max(1);
    let start = picker.selected.saturating_sub(visible.saturating_sub(1));
    for (row, (_, descriptor)) in table
        .into_iter()
        .flat_map(|table| picker.entries(table))
        .enumerate()
        .skip(start)
        .take(visible)
    {
        let style = if row == picker.selected {
            Style::new().fg(Color::Black).bg(Color::Yellow)
        } else {
            PANEL
        };
        lines.push(Line::styled(
            format!(
                "{}  FO {:X}+{:X}",
                escaped_text(&descriptor.name),
                descriptor.record.offset.get(),
                descriptor.record.len
            ),
            style,
        ));
    }
    if lines.len() == 1 {
        lines.push(Line::raw("No DLL descriptors available"));
    }
    frame.render_widget(Paragraph::new(lines).style(PANEL), content);
}

fn render_coff_auxiliaries(
    frame: &mut Frame<'_>,
    area: Rect,
    name: &str,
    rows: &[CoffAuxiliary],
    selected: usize,
    detail_scroll: usize,
) {
    let content = dialog_surface(frame, area, 110, 23, " COFF auxiliary records ", PANEL);
    let mut lines = vec![
        Line::raw("Enter raw record / Left, Right scroll details / Esc symbols"),
        Line::raw(format!(
            "{} auxiliary records for {}",
            rows.len(),
            escaped_text(name)
        )),
    ];
    let visible = content.height.saturating_sub(3).max(1) as usize;
    let start = selected.saturating_sub(visible.saturating_sub(1));
    for (index, row) in rows.iter().enumerate().skip(start).take(visible) {
        let style = if index == selected {
            Style::new().fg(Color::Black).bg(Color::Yellow)
        } else {
            PANEL
        };
        lines.push(Line::styled(
            format!(
                "{}  FO {:X}+{:X}",
                index + 1,
                row.record.offset.get(),
                row.record.len
            ),
            style,
        ));
    }
    if let Some(row) = rows.get(selected) {
        let detail = escaped_text(&row.detail);
        lines.push(Line::raw(
            detail.chars().skip(detail_scroll).collect::<String>(),
        ));
    }
    frame.render_widget(Paragraph::new(lines).style(PANEL), content);
}
