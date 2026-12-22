//! The stored PE import tables over the header summary (UX register HDR-26).

use hiewbie_core::formats::{BinaryFormat, Executable, FileRange};
use hiewbie_core::symbols::{PeImportKind, PeRawImport, PeRawImportCell, PeRawImportEntry, Symbol};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::list_scroll::ListScroll;
use super::pe_imports::ImportList;
use super::portable_header::titled;
use super::symbols::{arrowed, full_surface, render_rows};

/// The rows, and the import list to which Escape returns.
pub(super) struct RawImports {
    rows: Vec<PeRawImport>,
    pub(super) list: Option<Box<ImportList>>,
    pub(super) selected: usize,
}

impl RawImports {
    pub(super) fn new(
        rows: Vec<PeRawImport>,
        list: Option<Box<ImportList>>,
        selected: usize,
    ) -> Self {
        Self {
            rows,
            list,
            selected,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    /// The row that stores `symbol`, or the first row.
    pub(super) fn position(&self, symbol: Option<&Symbol>) -> usize {
        symbol
            .and_then(|symbol| {
                (0..self.rows.len()).find(|&row| self.record(row) == Some(symbol.record))
            })
            .unwrap_or(0)
    }

    /// The descriptor or the lookup entry of a row. The IAT stands in for an
    /// absent lookup table.
    pub(super) fn record(&self, row: usize) -> Option<FileRange> {
        match self.rows.get(row)? {
            PeRawImport::Descriptor { record, .. } => Some(*record),
            PeRawImport::Slot {
                lookup, address, ..
            } => lookup.or(*address).map(|cell| cell.record),
            PeRawImport::Problem(_) => None,
        }
    }

    /// The IAT entry of an import, or the first one of a descriptor.
    pub(super) fn address(&self, row: usize) -> Option<FileRange> {
        let row = match self.rows.get(row)? {
            PeRawImport::Descriptor { .. } => self.rows.get(row + 1)?,
            slot => slot,
        };
        match row {
            PeRawImport::Slot { address, .. } => address.map(|cell| cell.record),
            _ => None,
        }
    }

    /// The stored DLL name, or the hint before a function name.
    pub(super) fn name(&self, row: usize) -> Option<FileRange> {
        match self.rows.get(row)? {
            PeRawImport::Descriptor { name, .. } => name.as_ref().map(|(_, record)| *record),
            PeRawImport::Slot {
                entry: PeRawImportEntry::Name { record, .. },
                ..
            } => Some(*record),
            _ => None,
        }
    }

    /// The fields of the selected row that the table has no room for.
    pub(super) fn description(&self, row: usize) -> Option<String> {
        let at = |range: FileRange| format!("FO {:X}+{:X}", range.offset.get(), range.len);
        Some(match self.rows.get(row)? {
            PeRawImport::Descriptor { record, words, .. } => {
                let labels: &[&str] = match words.len() {
                    5 => &["INT", "Time", "Chain", "Name", "IAT"],
                    _ => &[
                        "Attr", "Name", "Mod", "IAT", "INT", "Bound", "Unload", "Time",
                    ],
                };
                // The table already shows INT and IAT.
                labels
                    .iter()
                    .zip(words)
                    .fold(at(*record), |text, (label, word)| {
                        if matches!(*label, "INT" | "IAT") {
                            text
                        } else {
                            format!("{text} {label} {word:X}")
                        }
                    })
            }
            PeRawImport::Slot {
                lookup,
                address,
                entry,
                ..
            } => {
                let cell = |label: &str, cell: &Option<PeRawImportCell>| {
                    cell.map_or_else(
                        || format!("no {label}"),
                        |cell| format!("{label} {}", at(cell.record)),
                    )
                };
                let entry = match entry {
                    PeRawImportEntry::Name { name, record, .. } => {
                        format!("name FO {:X} {name}", record.offset.get())
                    }
                    PeRawImportEntry::Ordinal(ordinal) => format!("ordinal {ordinal}"),
                    PeRawImportEntry::Unnamed(reason) => reason.clone(),
                };
                format!("{}; {}; {entry}", cell("INT", lookup), cell("IAT", address))
            }
            PeRawImport::Problem(text) => text.clone(),
        })
    }

    pub(super) fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        image: &Executable,
        selected: usize,
        scroll: &ListScroll,
    ) {
        let wide = image.format == BinaryFormat::Pe64;
        let digits = if wide { 16 } else { 8 };
        let labels = [
            (3, "Num"),
            (7, "INT"),
            (8 + digits, "IAT"),
            (9 + 2 * digits, "Hint"),
            (15 + 2 * digits, "Name"),
        ];
        let body = full_surface(
            frame,
            area,
            Line::from(titled(area.width.saturating_sub(12), &labels)),
            Line::from(if wide { "═ PE32+ " } else { "═ PE32 " }),
        );
        let count = self.rows.len();
        let first = scroll.show(selected, usize::from(body.height), count);
        render_rows(frame, body, first, selected, count, |row| {
            arrowed(&row_text(&self.rows[row], digits), usize::from(body.width))
        });
    }
}

fn row_text(row: &PeRawImport, digits: usize) -> String {
    let value = |value: Option<u64>| {
        value.map_or_else(|| "-".repeat(digits), |value| format!("{value:0digits$X}"))
    };
    match row {
        PeRawImport::Descriptor {
            kind,
            index,
            words,
            name,
            ..
        } => {
            let (lookup, address, label) = match kind {
                PeImportKind::Ordinary => (0, 4, "DLL"),
                PeImportKind::Delay => (4, 3, "Delay"),
            };
            let word = |field: usize| words.get(field).map(|word| u64::from(*word));
            format!(
                "{index:<5} {} {} {label:<5} {}",
                value(word(lookup)),
                value(word(address)),
                name.as_ref().map_or("<unreadable>", |(name, _)| name)
            )
        }
        PeRawImport::Slot {
            index,
            lookup,
            address,
            entry,
        } => {
            let (hint, name) = match entry {
                PeRawImportEntry::Name { hint, name, .. } => (hint.to_string(), name.clone()),
                PeRawImportEntry::Ordinal(ordinal) => ("Ord".into(), format!("#{ordinal}")),
                PeRawImportEntry::Unnamed(reason) => ("?".into(), reason.clone()),
            };
            format!(
                "{index:>5} {} {} {hint:>5} {name}",
                value(lookup.map(|cell| cell.value)),
                value(address.map(|cell| cell.value)),
            )
        }
        PeRawImport::Problem(text) => format!("    ! {text}"),
    }
}
