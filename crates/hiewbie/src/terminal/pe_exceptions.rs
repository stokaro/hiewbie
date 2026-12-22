//! The PE exception table over the header summary (UX register HDR-25).
//!
//! The rows come from the shared exception-directory and load-configuration
//! records, so the parser's checks and limits apply here too.

use hiewbie_core::formats::{
    Executable, Machine, PeException, PeExceptionKind, Rva, StructureKind, StructureStatus,
};
use ratatui::Frame;
use ratatui::layout::Rect;

use super::portable_header::{MACHO_TABLE_WIDTH, fitted_height, render_table, titled};

const EXCEPTION_DIRECTORY: usize = 3;
const LOAD_CONFIG_DIRECTORY: usize = 10;

/// A record that belongs to a row besides the table entry itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Link {
    Handler,
    Unwind,
}

impl Link {
    /// The record that `row` has for this link. The handler is the checked
    /// target of the unwind record, or of a SafeSEH entry.
    pub(super) fn record(self, image: &Executable, row: &PeException) -> Option<usize> {
        match self {
            Self::Unwind => row.unwind_index,
            Self::Handler => row
                .handler
                .and(match row.kind {
                    PeExceptionKind::SafeSeh => Some(row.record_index),
                    _ => row.unwind_index,
                })
                .filter(|&index| image.records[index].target.is_some()),
        }
    }
}

fn note(image: &Executable, row: &PeException) -> &'static str {
    let mapped = image.records[row.record_index].target.is_some();
    match row.kind {
        PeExceptionKind::Link => "refers to an entry",
        PeExceptionKind::SafeSeh if mapped => "SafeSEH",
        PeExceptionKind::Function if row.unwind.is_none() => "packed unwind",
        PeExceptionKind::Function if row.unwind_index.is_none() => "unwind not read",
        PeExceptionKind::Function
            if row.handler.is_none()
                && row.unwind_index.is_some_and(|index| {
                    image.records[index].status == StructureStatus::Unsupported
                }) =>
        {
            "unknown unwind"
        }
        PeExceptionKind::Function if mapped => "",
        _ => "not in the file",
    }
}

fn row_text(image: &Executable, index: usize, row: &PeException) -> String {
    let cell =
        |rva: Option<Rva>| rva.map_or_else(|| "-".repeat(8), |rva| format!("{:08X}", rva.get()));
    format!(
        " {index:>5} {} {} {} {} {}",
        cell(row.begin),
        cell(row.end),
        cell(row.unwind),
        cell(row.handler),
        note(image, row),
    )
}

/// The machine whose layout the rows follow, and whether the parser stopped
/// before the end of the stored table.
fn footer(image: &Executable) -> String {
    let (name, directory) = match image.machine {
        Machine::X86 => ("x86 SafeSEH", LOAD_CONFIG_DIRECTORY),
        Machine::X86_64 => ("AMD64", EXCEPTION_DIRECTORY),
        _ => ("AArch64", EXCEPTION_DIRECTORY),
    };
    let complete = image.records.iter().any(|record| {
        matches!(record.kind, StructureKind::PeDirectory { index, .. } if index == directory)
            && record.status == StructureStatus::Interpreted
    });
    format!("═ {name} {}", if complete { "" } else { "incomplete " })
}

pub(super) fn render(frame: &mut Frame<'_>, area: Rect, image: &Executable, selected: usize) {
    let rows: Vec<String> = image
        .pe_exceptions()
        .iter()
        .enumerate()
        .map(|(index, row)| row_text(image, index, row))
        .collect();
    render_table(
        frame,
        area,
        MACHO_TABLE_WIDTH,
        fitted_height(area, rows.len()),
        &titled(
            MACHO_TABLE_WIDTH,
            &[
                (3, "Num"),
                (7, "Begin"),
                (16, "End"),
                (25, "Unwind"),
                (34, "Handler"),
                (43, "Note"),
            ],
        ),
        &footer(image),
        &rows,
        selected,
    );
}

/// The file position and the decoded fields of the selected row.
pub(super) fn description(image: &Executable, selected: usize) -> Option<String> {
    let row = image.pe_exceptions().get(selected)?;
    let entry = &image.records[row.record_index];
    let shown = row
        .unwind_index
        .map_or(entry, |index| &image.records[index]);
    Some(format!(
        "FO {:X}+{:X}: {}",
        entry.record.offset.get(),
        entry.record.len,
        shown.detail
    ))
}
