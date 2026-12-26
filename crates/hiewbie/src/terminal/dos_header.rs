//! Native DOS summary over the checked executable metadata.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{DosHeader, DosStub, Executable};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::escaped_text;
use super::header_cells::{Cell, DECODER_ROWS, DecoderColumn, HeaderWindow, INVALID, cell};
use super::render::{PANEL, dialog_surface_with_dimmed_shadow};
use super::symbol_info::wrap;

const WIDTH: u16 = 48;
/// The rows that the surface adds around its content.
const CHROME: u16 = 4;
/// The cell after the values, which end in one column.
const VALUE_END: u16 = 41;

/// HIEW 8.63's DOS panel for the stub before a newer header, read from the
/// stored words whether or not DOS could load the stub.
pub(super) fn render_stub(frame: &mut Frame<'_>, area: Rect, image: &Executable, stub: DosStub) {
    // HIEW 8.63 lists the newer header's offset under NE and PE images, not under LE or LX.
    let new_exe =
        offers_new_exe(image, stub) && (image.ne.is_some() || super::pe_header::is_pe(image));
    render_panel(
        frame,
        area,
        stub.start,
        stub_rows(image, stub, new_exe),
        None,
        &[],
    );
}

/// HIEW 8.63's MZ window on a file without an executable header (UX register
/// FK-19): the stub panel over the first 40h bytes, without the NewExe row.
pub(super) fn render_raw(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    stub: DosStub,
    decoder: &str,
) {
    if image.inspection.is_some() {
        let rows = inspected_rows(image, stub);
        render_marked_panel(frame, area, stub.start, rows, Some(decoder), &[]);
        return;
    }
    render_panel(
        frame,
        area,
        stub.start,
        stub_rows(image, stub, false),
        Some(decoder),
        &[],
    );
}

/// The MZ window's rows over the tolerant reading of a DOS header that
/// strict parsing refused (UX register HDR-05): `??` for missing bytes and
/// a word that fails its check in red. A derived value is unknown when a
/// word it needs is missing, and red when one of them fails its check.
fn inspected_rows(image: &Executable, stub: DosStub) -> Vec<(&'static str, String, bool)> {
    let word = |name: &str| match word_cell(image, name) {
        Some(Cell::Value(word)) => (format!("{word:04X}"), false),
        Some(Cell::Invalid(word)) => (format!("{word:04X}"), true),
        Some(missing) => (missing.hex(4), false),
        None => ("????".to_owned(), false),
    };
    let pair = |segment: &str, offset: &str| {
        let ((segment, bad_segment), (offset, bad_offset)) = (word(segment), word(offset));
        (format!("{segment}:{offset}"), bad_segment || bad_offset)
    };
    // A value derived from `names`, or `??` when one of them is missing.
    let derived = |names: &[&str], value: u32| {
        let cells: Vec<_> = names.iter().map(|name| word_cell(image, name)).collect();
        if cells
            .iter()
            .any(|cell| matches!(cell, None | Some(Cell::Missing(_))))
        {
            ("????????".to_owned(), false)
        } else {
            (
                format!("{value:08X}"),
                cells.iter().flatten().any(Cell::is_invalid),
            )
        }
    };
    let rows = [
        ("Signature", word("e_magic")),
        ("Bytes on last page", word("e_cblp")),
        ("Pages in file", word("e_cp")),
        ("Relocations count", word("e_crlc")),
        ("Paragraphs in header", word("e_cparhdr")),
        ("Minimum memory", word("e_minalloc")),
        ("Maximum memory", word("e_maxalloc")),
        ("SS:SP setting", pair("e_ss", "e_sp")),
        ("Checksum", word("e_csum")),
        ("CS:IP setting", pair("e_cs", "e_ip")),
        ("Relocations table address", word("e_lfarlc")),
        ("Overlay number", word("e_ovno")),
        (
            "Overlay length",
            derived(&["e_cp", "e_cblp"], stub.overlay_length(image.slice.len)),
        ),
        (
            "Entry point",
            derived(&["e_cparhdr", "e_cs", "e_ip"], stub.entry_offset()),
        ),
    ];
    rows.into_iter()
        .map(|(label, (value, invalid))| (label, value, invalid))
        .collect()
}

/// The cell of the DOS header word `name`, such as `e_cp`.
fn word_cell(image: &Executable, name: &str) -> Option<Cell> {
    cell(image, &format!("DOS.{name}"))
}

/// Hiewbie's window for the explicit DOS COM interpretation (UX register
/// COM-01), in the frame of HIEW's MZ window. DOS chooses the load segment,
/// so the addresses are relative to the program segment prefix.
pub(super) fn render_com(frame: &mut Frame<'_>, area: Rect, image: &Executable, decoder: &str) {
    let rows = com_rows(image);
    render_panel(frame, area, image.slice.offset, rows, Some(decoder), &[]);
}

fn com_rows(image: &Executable) -> Vec<(&'static str, String)> {
    // The core maps the stored program, up to the end of the segment, as
    // one region at 0100h. An empty program has none.
    let program = image.regions.first();
    let mapped = program.map_or(0, |region| region.file.len);
    let address = |offset: u64| {
        program
            .and_then(|region| region.address.get().checked_add(offset))
            .map_or_else(|| "none".to_owned(), |address| format!("PSP:{address:04X}"))
    };
    let last = mapped
        .checked_sub(1)
        .map_or_else(|| "none".to_owned(), address);
    let past = image.slice.len.saturating_sub(mapped);
    let entry = image.entry.map_or_else(
        || "none".to_owned(),
        |_| format!("{:08X}", image.slice.offset.get()),
    );
    vec![
        ("Program size", format!("{:08X}", image.slice.len)),
        ("Mapped bytes", format!("{mapped:08X}")),
        ("Bytes past the segment", format!("{past:08X}")),
        ("First address, PSP-relative", address(0)),
        ("Last address, PSP-relative", last),
        ("CS:IP, PSP-relative", "PSP:0100".to_owned()),
        ("Entry file offset", entry),
    ]
}

fn stub_rows(image: &Executable, stub: DosStub, new_exe: bool) -> Vec<(&'static str, String)> {
    let word = |index: usize| format!("{:04X}", stub.words[index]);
    let rows = [
        ("Signature", word(0)),
        ("Bytes on last page", word(1)),
        ("Pages in file", word(2)),
        ("Relocations count", word(3)),
        ("Paragraphs in header", word(4)),
        ("Minimum memory", word(5)),
        ("Maximum memory", word(6)),
        ("SS:SP setting", stub.stack().to_string()),
        ("Checksum", word(9)),
        ("CS:IP setting", stub.entry().to_string()),
        ("Relocations table address", word(12)),
        ("Overlay number", word(13)),
        (
            "Overlay length",
            format!("{:08X}", stub.overlay_length(image.slice.len)),
        ),
    ];
    let new_exe = new_exe.then(|| ("NewExe offset", format!("{:08X}", stub.newer_header.get())));
    let entry = ("Entry point", format!("{:08X}", stub.entry_offset()));
    rows.into_iter().chain(new_exe).chain([entry]).collect()
}

/// Whether the stub panel offers the newer header. HIEW 8.63 drops the
/// NewExe row and F6 for a PE stub whose relocation table address lies inside
/// the 40h-byte header; NE, LE and LX stubs keep them, as before.
pub(super) fn offers_new_exe(image: &Executable, stub: DosStub) -> bool {
    !super::pe_header::is_pe(image) || stub.declares_newer_header()
}

/// The window of a DOS program. Returns whether it has no row for the notes
/// about the header.
pub(super) fn render_summary(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    dos: DosHeader,
    overlay: Option<usize>,
    decoder: &str,
) -> bool {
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
    let rows: Vec<_> = fields.into_iter().chain([("Entry point", entry)]).collect();
    // The title, the status row and the key bar stay visible.
    let used = rows.len() as u16 + CHROME + DECODER_ROWS + 3;
    let free = usize::from(area.height.saturating_sub(used));
    let notes = if overlay.is_some() {
        Vec::new()
    } else {
        note_rows(&image.notes, free)
    };
    let hidden = overlay.is_none() && notes.is_empty() && !image.notes.is_empty();
    render_panel(frame, area, start, rows, Some(decoder), &notes);
    hidden
}

/// The notes in at most `rows` rows. A mark says that F1 has the rest.
fn note_rows(notes: &[String], rows: usize) -> Vec<String> {
    const WIDTH: usize = VALUE_END as usize - 1;
    const MORE: &str = "… F1 Help";
    let mut lines: Vec<String> = notes
        .iter()
        .flat_map(|note| wrap(&escaped_text(note), WIDTH))
        .collect();
    if lines.len() > rows {
        lines.truncate(rows);
        if let Some(last) = lines.last_mut() {
            let room = WIDTH - MORE.chars().count();
            let shown: String = last.chars().take(room).collect();
            *last = format!("{}{MORE}", shown.trim_end());
        }
    }
    lines
}

/// Draw the labeled rows, then the `notes`.
/// The window of the file's own header names its decoder; the stub panel of a
/// newer executable does not.
fn render_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    start: FileOffset,
    rows: Vec<(&str, String)>,
    decoder: Option<&str>,
    notes: &[String],
) {
    let rows = rows
        .into_iter()
        .map(|(label, value)| (label, value, false))
        .collect();
    render_marked_panel(frame, area, start, rows, decoder, notes);
}

/// [`render_panel`] with each value marked when it fails its check.
fn render_marked_panel(
    frame: &mut Frame<'_>,
    area: Rect,
    start: FileOffset,
    rows: Vec<(&str, String, bool)>,
    decoder: Option<&str>,
    notes: &[String],
) {
    let title = Line::from(format!(" at {:08X} ", start.get())).centered();
    let height = (rows.len() + notes.len()) as u16;
    let content = match decoder {
        Some(decoder) => HeaderWindow {
            width: WIDTH,
            rows: height,
            title,
            label: "Decoder",
            decoder,
            column: DecoderColumn::End(VALUE_END),
        }
        .render(frame, area),
        None => {
            dialog_surface_with_dimmed_shadow(frame, area, WIDTH, height + CHROME, title, PANEL)
        }
    };
    let notes = notes.iter().map(|note| Line::raw(format!(" {note}")));
    let lines: Vec<_> = rows
        .into_iter()
        .map(|(label, value, invalid)| {
            let value = format!("{value:>12}");
            Line::from(vec![
                Span::raw(format!(" {label:<28}")),
                if invalid {
                    Span::styled(value, PANEL.fg(INVALID))
                } else {
                    Span::raw(value)
                },
                Span::raw(" "),
            ])
        })
        .chain(notes)
        .collect();
    let text_rows = content.height.min(lines.len() as u16);
    let body = Rect::new(content.x, content.y, content.width, text_rows);
    frame.render_widget(Paragraph::new(lines).style(PANEL), body);
}
