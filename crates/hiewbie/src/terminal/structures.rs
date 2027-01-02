//! Navigate format metadata separately from its optional checked target bytes.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::analysis::{AnalysisDialog, AnalysisPage};
use super::pe_resources;
use super::render::{list_surface, popup};
use super::symbol_info::SymbolInfo;
use super::symbols::{arrowed, render_rows};
use super::{ByteSource, Ui, escaped_text};

impl<S: ByteSource> Ui<S> {
    /// The records of the parser, in the form of a HIEW list. F5 Info shows what has no
    /// column.
    pub(super) fn render_structure_dialog(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        dialog: &AnalysisDialog,
    ) {
        let image = self.editor.executable();
        if let Some(image) = image.filter(|_| dialog.page == AnalysisPage::PeResources) {
            pe_resources::render(frame, area, image, dialog);
            return;
        }
        let count = image.map_or(0, |image| dialog.structure_count(image));
        let logical = image.is_some_and(|image| {
            dialog
                .structure_rows_from(image, dialog.selected)
                .next()
                .is_some_and(|(index, _)| {
                    image.linear_range_at_record(index, false).is_some()
                        || image.compressed_at_record(index, false).is_some()
                })
        });
        let keys = if logical {
            format!(" {count} records, 'R' = record, 'D' = logical bytes ")
        } else {
            format!(" {count} records, 'R' = record ")
        };
        let below_title = Rect::new(
            area.x,
            area.y.saturating_add(1),
            area.width,
            area.height.saturating_sub(1),
        );
        let body = list_surface(
            frame,
            area,
            popup(
                below_title,
                area.width.saturating_sub(4).min(110),
                area.height.saturating_sub(4),
            ),
            Line::from("═ Num Status | Record | Name "),
            Line::from(keys).centered(),
        );
        let Some(image) = image else {
            let problem = self.editor.analysis_problem().map_or_else(
                || "Structures are unavailable; raw bytes remain accessible".into(),
                escaped_text,
            );
            render_rows(frame, body, 0, usize::MAX, 1, |_| problem.clone());
            return;
        };
        if count == 0 {
            render_rows(frame, body, 0, usize::MAX, 1, |_| "No records".into());
            return;
        }
        let first = dialog
            .selected
            .saturating_sub(usize::from(body.height).saturating_sub(1));
        let width = usize::from(body.width);
        render_rows(frame, body, first, dialog.selected, count, |row| {
            dialog.structure_rows_from(image, row).next().map_or_else(
                String::new,
                |(index, record)| {
                    let text = format!(
                        "{index:>4} {} | {} | {}",
                        record.status,
                        record.kind,
                        escaped_text(&record.name)
                    );
                    arrowed(&text, width)
                },
            )
        });
    }

    /// The `Info` window of the selected record.
    pub(super) fn structure_info(&self, dialog: &AnalysisDialog) -> Option<SymbolInfo> {
        let image = self.editor.executable()?;
        let (index, record) = dialog.structure_rows_from(image, dialog.selected).next()?;
        let range = |offset: u64, len: u64| format!("FO {offset:X}+{len:X}");
        let target = match record.target.filter(|target| target.len > 0) {
            Some(target) => range(target.offset.get(), target.len),
            None => match (record.target_point(), image.logical_target(index)) {
                (Some(point), _) => format!("FO {:X}, an address without bytes", point.get()),
                (None, Some(logical)) => {
                    let place = if image.linear_range_at_record(index, false).is_some() {
                        format!("P{} ", logical.section)
                    } else {
                        "L ".into()
                    };
                    format!(
                        "{place}+{:X}+{:X}, logical bytes, read-only",
                        logical.offset.get(),
                        logical.len
                    )
                }
                (None, None) => "not available".into(),
            },
        };
        let arguments = crate::structure_output::page_arguments(
            image,
            "--structures --structure-page",
            index / crate::structure_output::PAGE_SIZE,
        );
        let mut rows = vec![
            ("Name", escaped_text(&record.name)),
            (
                "Record",
                range(record.record.offset.get(), record.record.len),
            ),
            ("Target", target),
            ("Details", escaped_text(&record.detail)),
            ("Print", arguments),
            ("State", format!("generation {}", image.generation)),
        ];
        rows.extend(image.notes.iter().map(|note| ("Note", escaped_text(note))));
        Some(SymbolInfo::new(" Record ", rows))
    }
}
