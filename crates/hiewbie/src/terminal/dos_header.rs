//! Native DOS summary over the checked executable metadata.

use hiewbie_core::formats::{DosHeader, Executable};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

use super::escaped_text;
use super::render::{PANEL, dialog_surface_with_dimmed_shadow};

const WIDTH: u16 = 48;
const HEIGHT: u16 = 18;

pub(super) fn render_summary(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    dos: DosHeader,
    overlay: Option<usize>,
) {
    let overlay = overlay.and_then(|index| {
        Some((
            image.dos_overlays().get(index)?,
            image.dos_overlay_fields(index)?,
        ))
    });
    let (dos, start, fields) = overlay.map_or(
        (dos, image.slice.offset, image.fields.as_slice()),
        |(overlay, fields)| (overlay.header, overlay.range.offset, fields),
    );
    let field = |name| {
        fields
            .iter()
            .find(|field| {
                let key = if overlay.is_some() {
                    field.name.rsplit('.').next()
                } else {
                    field.name.strip_prefix("DOS.")
                };
                key == Some(name)
            })
            .map_or_else(|| "-".into(), |field| format!("{:04X}", field.value))
    };
    let entry = dos.entry_file_offset().map_or_else(
        || "unavailable".into(),
        |offset| format!("{:08X}", offset.get() - start.get()),
    );
    let fields = [
        ("Signature", field("e_magic")),
        ("Bytes on last page", field("e_cblp")),
        ("Pages in file", field("e_cp")),
        ("Relocations count", field("e_crlc")),
        ("Paragraphs in header", field("e_cparhdr")),
        ("Minimum memory", field("e_minalloc")),
        ("Maximum memory", field("e_maxalloc")),
        ("SS:SP setting", dos.stack.to_string()),
        ("Checksum", field("e_csum")),
        ("CS:IP setting", dos.entry.to_string()),
        ("Relocations table address", field("e_lfarlc")),
        ("Overlay number", field("e_ovno")),
        (
            "Overlay length",
            format!("{:08X}", dos.overlay.map_or(0, |range| range.len)),
        ),
    ];
    let stub = image.dos_stub.is_some();
    // HIEW 8.63 lists the newer header's offset under NE and PE images, not under LE or LX.
    let show_new_exe_offset = stub && (image.ne.is_some() || super::pe_header::is_pe(image));
    let diagnostics = if stub || overlay.is_some() || image.notes.is_empty() {
        0
    } else {
        4
    };
    let title = Line::from(format!(" at {:08X} ", start.get())).centered();
    let content = dialog_surface_with_dimmed_shadow(
        frame,
        area,
        WIDTH,
        HEIGHT + diagnostics + u16::from(show_new_exe_offset),
        title,
        PANEL,
    );
    let new_header = dos
        .newer_header
        .filter(|_| show_new_exe_offset)
        .map(|offset| ("NewExe offset", format!("{:08X}", offset.get())));
    let lines: Vec<_> = fields
        .into_iter()
        .chain(new_header)
        .chain([("Entry point", entry)])
        .map(|(label, value)| Line::raw(format!(" {label:<28}{value:>12} ")))
        .collect();
    let field_rows = lines.len() as u16;
    frame.render_widget(
        Paragraph::new(lines).style(PANEL),
        Rect::new(
            content.x,
            content.y,
            content.width,
            content.height.min(field_rows),
        ),
    );
    if content.height > field_rows {
        let notes: Vec<_> = image
            .notes
            .iter()
            .take(3)
            .map(|note| Line::raw(escaped_text(note)))
            .collect();
        frame.render_widget(
            Paragraph::new(notes).style(PANEL).wrap(Wrap { trim: true }),
            Rect::new(
                content.x,
                content.y + field_rows,
                content.width,
                content.height - field_rows,
            ),
        );
    }
}
