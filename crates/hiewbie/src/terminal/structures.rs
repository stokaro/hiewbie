//! Navigate format metadata separately from its optional checked target bytes.

use hiewbie_core::formats::StructureKind;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use super::analysis::{AnalysisDialog, AnalysisPage};
use super::pe_resources;
use super::render::{PANEL, dialog_surface};
use super::{ByteSource, Ui, escaped_text};

impl<S: ByteSource> Ui<S> {
    pub(super) fn render_structure_dialog(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        dialog: &AnalysisDialog,
    ) {
        let title = match dialog.page {
            AnalysisPage::PeDirectories => " PE directories ",
            AnalysisPage::PeResources => " PE resources ",
            _ => " Format structure records ",
        };
        let content = dialog_surface(frame, area, 110, 26, title, PANEL);
        let actions = if dialog.page == AnalysisPage::PeDirectories {
            "Enter or F5 target in Hex / R descriptor / Esc PE header"
        } else if dialog.page == AnalysisPage::PeResources {
            "Enter payload / R data entry / F9 Store / Esc PE header"
        } else {
            "Enter target / R record / F8 headers / Esc close"
        };
        let mut lines = vec![
            Line::raw(actions),
            Line::raw("Up/Down, PgUp/PgDn, Home/End select; Left/Right scroll detail"),
        ];
        let mut detail = String::new();
        if let Some(image) = self.editor.executable() {
            lines.push(Line::raw(format!(
                "{} records | generation {} | {} coverage notes",
                dialog.structure_rows(image).count(),
                image.generation,
                image.notes.len()
            )));
            if dialog.page == AnalysisPage::PeDirectories {
                lines.push(Line::raw(
                    "  #  Directory                  Address          Size",
                ));
            }
            if dialog.page == AnalysisPage::PeResources {
                lines.push(Line::raw("Type                  Bytes  Language  Resource"));
            }
            // Prioritize a selectable row on small terminals; details can also
            // be printed completely through the same paged CLI record model.
            let visible = content
                .height
                .saturating_sub((lines.len() + 6) as u16)
                .clamp(1, 8) as usize;
            let start = dialog.selected.saturating_sub(visible.saturating_sub(1));
            for (row, (index, record)) in dialog
                .structure_rows(image)
                .enumerate()
                .skip(start)
                .take(visible)
            {
                let style = if row == dialog.selected {
                    Style::new().fg(Color::Black).bg(Color::Yellow)
                } else {
                    PANEL
                };
                let label = match (dialog.page, record.kind) {
                    (
                        AnalysisPage::PeDirectories,
                        StructureKind::PeDirectory {
                            index,
                            address,
                            size,
                            ..
                        },
                    ) => {
                        let name = record
                            .name
                            .split_once(' ')
                            .map_or(record.name.as_str(), |(_, name)| name);
                        let domain = if index == 4 { "FO" } else { "RVA" };
                        format!(
                            "{index:>3}  {:<23} {domain:>3} {address:08X}    {size:08X}",
                            escaped_text(name)
                        )
                    }
                    (AnalysisPage::PeResources, StructureKind::ResourceData) => image
                        .pe_resources()
                        .binary_search_by_key(&index, |resource| resource.record_index)
                        .map_or_else(
                            |_| escaped_text(&record.name),
                            |position| pe_resources::row(&image.pe_resources()[position]),
                        ),
                    _ => format!(
                        "{index:>4} {} | {} | {}",
                        record.status,
                        record.kind,
                        escaped_text(&record.name)
                    ),
                };
                lines.push(Line::styled(label, style));
            }
            if let Some((index, record)) = dialog.structure_rows(image).nth(dialog.selected) {
                let range = image.linear_range_at_record(index, false).is_some();
                if range || image.compressed_at_record(index, false).is_some() {
                    lines[0] = Line::raw(if record.target.is_some_and(|target| target.len > 0) {
                        "Enter raw target / R record / D logical bytes / Esc close"
                    } else {
                        "D logical bytes / R record / F8 headers / Esc close"
                    });
                }
                lines.push(Line::raw(format!(
                    "Record FO {:X}+{:X}",
                    record.record.offset.get(),
                    record.record.len
                )));
                lines.push(Line::raw(
                    record.target.filter(|target| target.len > 0).map_or_else(
                        || {
                            if let Some(point) = record.target_point() {
                                return format!("Target FO {:X} (address only)", point.get());
                            }
                            image.logical_target(index).map_or_else(
                                || "Target unavailable; R still follows metadata bytes".to_owned(),
                                |logical| if range {
                                    format!(
                                        "Logical target P{} +{:X}+{:X}; D opens read-only range",
                                        logical.section, logical.offset.get(), logical.len,
                                    )
                                } else {
                                    format!(
                                        "Logical target L +{:X}+{:X}; D opens read-only bytes",
                                        logical.offset.get(),
                                        logical.len
                                    )
                                },
                            )
                        },
                        |target| format!("Target FO {:X}+{:X}", target.offset.get(), target.len),
                    ),
                ));
                lines.push(Line::raw(format!(
                    "Detail at character {}; {} prints in full",
                    dialog.detail_scroll,
                    crate::structure_output::page_arguments(
                        image,
                        "--structures --structure-page",
                        index / crate::structure_output::PAGE_SIZE,
                    ),
                )));
                detail = escaped_text(&record.detail)
                    .chars()
                    .skip(dialog.detail_scroll)
                    .collect();
            } else {
                lines.push(Line::raw("<no structure records exposed for this image>"));
            }
        } else {
            lines.push(Line::raw(
                "<structures unavailable; raw bytes remain accessible>",
            ));
            if let Some(problem) = self.editor.analysis_problem() {
                detail = escaped_text(problem);
            }
        }
        let header_height = (lines.len() as u16).min(content.height);
        frame.render_widget(Paragraph::new(lines).style(PANEL), content);
        if content.height > header_height {
            let details = Rect {
                y: content.y + header_height,
                height: content.height - header_height,
                ..content
            };
            frame.render_widget(
                Paragraph::new(detail)
                    .style(PANEL)
                    .wrap(Wrap { trim: false }),
                details,
            );
        }
    }
}
