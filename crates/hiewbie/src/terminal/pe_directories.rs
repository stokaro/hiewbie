//! The data directory table of a PE image (F8 F10), as in HIEW 8.63: the
//! stored RVA and size of each row, with F3 Edit, F5 RVA and F7 Clear.
//!
//! F2 Info is an addition. It shows what the table has no column for: where
//! the row is stored, which bytes it names and what the parser found there.

use hiewbie_core::formats::{Executable, PeDirectoryRow};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::super::modal_keys::Binding;
use super::super::render::{list_surface, popup};
use super::super::symbol_info::SymbolInfo;
use super::super::symbols::render_rows;
use super::pe_edit::{Action, pe};
use super::{AnalysisAction, SYMBOL_INFO};

/// The names of HIEW 8.63, in stored order.
const NAMES: [&str; 16] = [
    "Export",
    "Import",
    "Resource",
    "Exception",
    "Security",
    "Fixups",
    "Debug",
    "Description",
    "MIPS GP",
    "TLS",
    "Load config",
    "Bound Import",
    "Import Table",
    "Delay Import",
    "COM Runtime",
    "(reserved)",
];

const WIDTH: u16 = 38;
/// 16 rows, the frame and one free row above and below it. HIEW keeps this
/// height for a header with fewer directories.
const HEIGHT: u16 = 20;

const READ_ONLY: &str = "The document is open read-only";

/// The name of directory `index`. The format names the first 16 only.
pub(super) fn name(index: usize) -> String {
    NAMES
        .get(index)
        .map_or_else(|| format!("#{index}"), |name| (*name).to_owned())
}

pub(super) fn bindings(read_only: bool) -> [Binding<AnalysisAction>; 5] {
    [
        Binding::help_key(AnalysisAction::Help),
        SYMBOL_INFO,
        Binding::new(3, "Edit", pe(Action::Edit))
            .documented("Edit the RVA and the size of the directory")
            .disabled_if(read_only, READ_ONLY),
        Binding::new(5, "RVA", AnalysisAction::PeDirectoryTarget)
            .documented("Go to the bytes of the directory in Hex"),
        Binding::new(7, "Clear", pe(Action::Clear))
            .documented("Fill the RVA and the size with zeros")
            .disabled_if(read_only, READ_ONLY),
    ]
}

fn row_text(row: &PeDirectoryRow) -> String {
    format!(
        "{:<12} {:08X} {:08X}",
        name(row.index),
        row.address,
        row.size
    )
}

pub(super) fn render(frame: &mut Frame<'_>, area: Rect, image: &Executable, selected: usize) {
    let below_title = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(1),
    );
    let body = list_surface(
        frame,
        area,
        popup(below_title, WIDTH, HEIGHT),
        Line::from("═    Name       RVA      Size  "),
        Line::default(),
    );
    let rows: Vec<_> = image.pe_directories().collect();
    let first = selected.saturating_sub(usize::from(body.height).saturating_sub(1));
    render_rows(frame, body, first, selected, rows.len(), |row| {
        row_text(&rows[row])
    });
}

/// The `Info` window of a row.
pub(super) fn info(image: &Executable, selected: usize) -> Option<SymbolInfo> {
    let row = image.pe_directories().nth(selected)?;
    let record = image.records.get(row.record_index)?;
    Some(SymbolInfo::directory(name(row.index), record))
}
