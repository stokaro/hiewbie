//! Native PE summary and section layout over the shared executable model.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{BinaryFormat, Executable};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;
use time::OffsetDateTime;

use super::escaped_text;
use super::render::{FOCUSED_ROW, PANEL, dialog_surface_with_dimmed_shadow};

// HIEW 8.63 draws the summary as a 70-cell frame in a 74-cell panel with a dimmed shadow.
// The panel adds a border and a blank row above and below the summary rows.
const SUMMARY_WIDTH: u16 = 74;
const SUMMARY_FRAME_ROWS: u16 = 4;
const LEFT_WIDTH: u16 = 32;
const RIGHT_WIDTH: u16 = 31;
const OVERLAY_LABEL_WIDTH: usize = 15;

pub(super) fn is_pe(image: &Executable) -> bool {
    matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
}

pub(super) fn header_address(image: &Executable) -> Option<u64> {
    image
        .fields
        .iter()
        .find(|field| field.name == "DOS.e_lfanew")
        .map(|field| field.value)
}

/// The COFF machine names of HIEW 8.63 in the order of its machine list.
/// The summary, the header field list and the list's picker share them.
pub(super) const MACHINES: [(u16, &str); 29] = [
    (0x014c, "Intel386"),
    (0x014d, "Intel486"),
    (0x014e, "Pentium"),
    (0x0162, "MIPS-I"),
    (0x0163, "MIPS-II"),
    (0x0166, "MIPS-III"),
    (0x0168, "MIPS-IV"),
    (0x0169, "WCEMIPSV2"),
    (0x0184, "ALPHA"),
    (0x01a2, "SH3"),
    (0x01a3, "SH3DSP"),
    (0x01a4, "SH3E"),
    (0x01a6, "SH4"),
    (0x01a8, "SH5"),
    (0x01c0, "ARM"),
    (0x01c2, "THUMB"),
    (0x01d3, "AM33"),
    (0x01f0, "PPC"),
    (0x01f1, "PPCFP"),
    (0x0200, "IA64"),
    (0x0266, "MIPS16"),
    (0x0268, "M68K"),
    (0x0284, "ALPHA64"),
    (0x0366, "MIPSFPU"),
    (0x0466, "MIPSFPU16"),
    (0x0520, "TRICORE"),
    (0x0601, "MPPC"),
    (0x8664, "AMD64"),
    (0x9041, "M32R"),
];

/// The subsystem names of HIEW 8.63 in the order of its subsystem list.
pub(super) const SUBSYSTEMS: [(u16, &str); 10] = [
    (1, "Native"),
    (2, "GUI"),
    (3, "Console"),
    (5, "OS/2 char"),
    (7, "Posix char"),
    (9, "WindowsCE"),
    (10, "EFI app"),
    (11, "EFI boot"),
    (12, "EFI driver"),
    (13, "EFI ROM"),
];

/// HIEW 8.63 shows any other value in decimal and in parentheses,
/// including ARMNT (1C4h) and ARM64 (AA64h). Hiewbie names ARM64, as the
/// ELF and Mach-O headers do (UX register H21-19).
pub(super) fn machine_name(machine: u64) -> String {
    if machine == 0xaa64 {
        return "ARM64".to_owned();
    }
    known_name(&MACHINES, machine)
}

pub(super) fn subsystem_name(subsystem: u64) -> String {
    known_name(&SUBSYSTEMS, subsystem)
}

fn known_name(names: &[(u16, &str)], value: u64) -> String {
    names
        .iter()
        .find(|(code, _)| u64::from(*code) == value)
        .map_or_else(|| format!("({value})"), |(_, name)| (*name).to_owned())
}

fn summary_rows(image: &Executable, utc: bool) -> Vec<[(&'static str, String); 2]> {
    let fields = image
        .fields
        .iter()
        .take_while(|field| !field.name.starts_with("Section["));
    let value = |name| {
        fields
            .clone()
            .find(|field| field.name == name)
            .map_or(0, |field| field.value)
    };
    let hex = |name, width| format!("{:0width$X}", value(name));
    let decimal = |name| value(name).to_string();
    let version = |major, minor| format!("{}.{:02}", value(major), value(minor));
    let pointer = |name| {
        let value = value(name);
        if image.format == BinaryFormat::Pe64 {
            format!("{:08X}`{:08X}", value >> 32, value as u32)
        } else {
            format!("{value:08X}")
        }
    };
    let machine = machine_name(value("COFF.Machine"));
    let subsystem = subsystem_name(value("Optional.Subsystem"));
    // PE32 shows each reserve and commit pair on one row; PE32+ splits them.
    let reserve_commit = |reserve, commit| format!("{}/{}", hex(reserve, 8), hex(commit, 8));
    let base_of_data = if image.format == BinaryFormat::Pe32 {
        ("Base of data", hex("Optional.BaseOfData", 8))
    } else {
        ("", String::new())
    };
    let mut rows = vec![
        [
            ("Count of sections", decimal("COFF.NumberOfSections")),
            ("Machine", machine),
        ],
        [
            (
                "Symbol table",
                format!(
                    "{}[{}]",
                    hex("COFF.PointerToSymbolTable", 8),
                    hex("COFF.NumberOfSymbols", 8)
                ),
            ),
            (
                if utc { "UTC" } else { "" },
                timestamp(value("COFF.TimeDateStamp"), utc),
            ),
        ],
        [
            (
                "Size of optional header",
                hex("COFF.SizeOfOptionalHeader", 4),
            ),
            ("Magic optional header", hex("Optional.Magic", 4)),
        ],
        [
            (
                "Linker version",
                version("Optional.MajorLinkerVersion", "Optional.MinorLinkerVersion"),
            ),
            (
                "OS version",
                version(
                    "Optional.MajorOperatingSystemVersion",
                    "Optional.MinorOperatingSystemVersion",
                ),
            ),
        ],
        [
            (
                "Image version",
                version("Optional.MajorImageVersion", "Optional.MinorImageVersion"),
            ),
            (
                "Subsystem version",
                version(
                    "Optional.MajorSubsystemVersion",
                    "Optional.MinorSubsystemVersion",
                ),
            ),
        ],
        [
            ("Entry point", hex("Optional.AddressOfEntryPoint", 8)),
            ("Size of code", hex("Optional.SizeOfCode", 8)),
        ],
        [
            (
                "Size of init data",
                hex("Optional.SizeOfInitializedData", 8),
            ),
            (
                "Size of uninit data",
                hex("Optional.SizeOfUninitializedData", 8),
            ),
        ],
        [
            ("Size of image", hex("Optional.SizeOfImage", 8)),
            ("Size of header", hex("Optional.SizeOfHeaders", 8)),
        ],
        [
            ("Base of code", hex("Optional.BaseOfCode", 8)),
            base_of_data,
        ],
        [
            ("Image base", pointer("Optional.ImageBase")),
            ("Subsystem", subsystem),
        ],
        [
            ("Section alignment", hex("Optional.SectionAlignment", 8)),
            ("File alignment", hex("Optional.FileAlignment", 8)),
        ],
    ];
    if image.format == BinaryFormat::Pe64 {
        rows.extend([
            [
                ("Stack", pointer("Optional.SizeOfStackReserve")),
                ("Heap", pointer("Optional.SizeOfHeapReserve")),
            ],
            [
                ("Stack commit", pointer("Optional.SizeOfStackCommit")),
                ("Heap commit", pointer("Optional.SizeOfHeapCommit")),
            ],
        ]);
    } else {
        rows.push([
            (
                "Stack",
                reserve_commit("Optional.SizeOfStackReserve", "Optional.SizeOfStackCommit"),
            ),
            (
                "Heap",
                reserve_commit("Optional.SizeOfHeapReserve", "Optional.SizeOfHeapCommit"),
            ),
        ]);
    }
    rows.push([
        ("Checksum", hex("Optional.CheckSum", 8)),
        ("Number of dirs", decimal("Optional.NumberOfRvaAndSizes")),
    ]);
    rows
}

pub(super) fn render_summary(frame: &mut Frame<'_>, area: Rect, image: &Executable, utc: bool) {
    let overlay = overlay_row(image);
    let rows = summary_rows(image, utc);
    let row_count = rows.len() as u16;
    let body = dialog_surface_with_dimmed_shadow(
        frame,
        area,
        SUMMARY_WIDTH,
        SUMMARY_FRAME_ROWS + row_count + u16::from(overlay.is_some()),
        "",
        PANEL,
    );
    if body.width >= 1 + LEFT_WIDTH + 3 + RIGHT_WIDTH {
        for (index, [(left, left_value), (right, right_value)]) in
            rows.into_iter().take(usize::from(body.height)).enumerate()
        {
            let y = body.y + index as u16;
            summary_column(frame, body.x + 1, y, LEFT_WIDTH, left, &left_value);
            frame.render_widget(
                Paragraph::new("│").style(PANEL),
                Rect::new(body.x + LEFT_WIDTH + 2, y, 1, 1),
            );
            summary_column(
                frame,
                body.x + LEFT_WIDTH + 4,
                y,
                RIGHT_WIDTH,
                right,
                &right_value,
            );
        }
        if let Some(overlay) = overlay
            && body.height > row_count
        {
            frame.render_widget(
                Paragraph::new(overlay).style(PANEL),
                Rect::new(body.x + 1, body.y + row_count, body.width - 1, 1),
            );
        }
    } else {
        let rows = rows
            .into_iter()
            .flatten()
            .filter(|(label, value)| !label.is_empty() || !value.is_empty());
        let lines: Vec<_> = rows
            .map(|(label, value)| (label.to_owned(), value))
            .chain(overlay.map(|row| (String::new(), row)))
            .collect();
        for (index, (label, value)) in lines.iter().take(usize::from(body.height)).enumerate() {
            summary_column(
                frame,
                body.x,
                body.y + index as u16,
                body.width,
                label,
                value,
            );
        }
    }
}

/// The bytes after the last stored section, as HIEW 8.63 reports them.
/// HIEW rounds each stored size up to the file alignment first.
fn overlay_row(image: &Executable) -> Option<String> {
    let alignment = image
        .fields
        .iter()
        .take_while(|field| !field.name.starts_with("Section["))
        .find(|field| field.name == "Optional.FileAlignment")
        .map_or(0, |field| field.value);
    let end = image
        .pe_sections()
        .iter()
        .filter(|section| section.raw_size != 0)
        .filter_map(|section| {
            let size = if alignment > 1 {
                section.raw_size.checked_next_multiple_of(alignment)?
            } else {
                section.raw_size
            };
            section.raw_offset.get().checked_add(size)
        })
        .max()?;
    let file_end = image.slice.offset.get().checked_add(image.slice.len)?;
    let len = file_end.checked_sub(end).filter(|len| *len != 0)?;
    Some(format!(
        "{:<OVERLAY_LABEL_WIDTH$}{end:08X}[{len:08X}/{len}/{}]",
        "Overlay",
        overlay_size(len)
    ))
}

/// HIEW 8.63 truncates the size to three decimals and uses a comma.
fn overlay_size(len: u64) -> String {
    const KIB: u64 = 1 << 10;
    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    let (scale, unit) = if len >= GIB {
        (GIB, "Gb")
    } else if len >= MIB {
        (MIB, "Mb")
    } else {
        (KIB, "Kb")
    };
    let thousandths = (len % scale) * 1000 / scale;
    format!("{},{thousandths:03} {unit}", len / scale)
}

fn summary_column(frame: &mut Frame<'_>, x: u16, y: u16, width: u16, label: &str, value: &str) {
    let value_width = (value.len() as u16).min(width);
    let label_width = width.saturating_sub(value_width + 1);
    frame.render_widget(
        Paragraph::new(label).style(PANEL),
        Rect::new(x, y, label_width, 1),
    );
    frame.render_widget(
        Paragraph::new(value).right_aligned().style(PANEL),
        Rect::new(x + width - value_width, y, value_width, 1),
    );
}

fn timestamp(seconds: u64, utc: bool) -> String {
    let Some(clock) = i64::try_from(seconds)
        .ok()
        .and_then(|value| OffsetDateTime::from_unix_timestamp(value).ok())
    else {
        return format!("{seconds:08X}");
    };
    let clock = if utc {
        clock
    } else {
        time::UtcOffset::local_offset_at(clock)
            .ok()
            .and_then(|offset| clock.checked_to_offset(offset))
            .unwrap_or(clock)
    };
    let weekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{} {} {:02} {:02}:{:02}:{:02} {}",
        weekdays[usize::from(clock.weekday().number_days_from_sunday())],
        months[clock.month() as usize - 1],
        clock.day(),
        clock.hour(),
        clock.minute(),
        clock.second(),
        clock.year(),
    )
}

/// A malformed descriptor keeps its row even though it has no load region.
/// Match by the stored section header so the highlighted ordinal stays correct.
pub(super) fn current_section(image: &Executable, cursor: FileOffset) -> Option<usize> {
    let region = image
        .regions
        .iter()
        .find(|region| region.file.contains(cursor))?;
    image
        .pe_sections()
        .binary_search_by_key(&region.header.offset, |section| section.header.offset)
        .ok()
}

/// Draw the empty ObjTbl frame and return its row area. H21 ObjTbl has a
/// 63×14 frame below the document title and a one-cell margin on each side
/// of its 59-column selection. TE uses the same table.
pub(super) fn object_table(frame: &mut Frame<'_>, area: Rect, offset_out: bool) -> Rect {
    use ratatui::layout::Margin;
    use ratatui::text::Line;

    use super::render::{nested_table_surface, popup};

    let below_title = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(1),
    );
    nested_table_surface(
        frame,
        area,
        popup(below_title, 67, 16),
        Line::from("═Number  Name   VirtSize   RVA    PhysSize  Offset    Flag"),
        if offset_out {
            Line::from("═ Offset out ")
        } else {
            Line::default()
        },
    )
    .inner(Margin::new(1, 0))
}

/// The row count and row text of a changed ObjTbl working copy.
pub(super) type WorkingRows<'a> = (usize, &'a dyn Fn(usize) -> Option<String>);

/// Draw ObjTbl. `offset_out` names the bottom frame when the cursor lies in
/// no section; HIEW 8.63 drops that label after F8 Delete.
pub(super) fn render_sections(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
    offset_out: bool,
    working: Option<WorkingRows<'_>>,
) {
    use ratatui::style::Color;

    use super::render::HEADER;

    let sections = image.pe_sections();
    let body = object_table(frame, area, offset_out);
    if body.is_empty() {
        return;
    }
    let visible = usize::from(body.height);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    let style = |index: usize| {
        if index == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        }
    };
    if let Some((count, text)) = working {
        for (row, index) in (start..count).take(visible).enumerate() {
            frame.render_widget(
                Paragraph::new(text(index).unwrap_or_default()).style(style(index)),
                Rect::new(body.x, body.y + row as u16, body.width, 1),
            );
        }
        return;
    }
    for (row, section) in sections.iter().skip(start).take(visible).enumerate() {
        let index = start + row;
        let style = style(index);
        let marker = if section.unavailable.is_some() {
            '!'
        } else {
            ' '
        };
        let name = escaped_text(&section.name);
        let text = format!(
            "{:>5}{marker}{name:<8.8} {:08X} {:08X} {:08X} {:08X} {:08X}",
            index + 1,
            section.virtual_size,
            section.rva.get(),
            section.raw_size,
            section.raw_offset.get(),
            section.characteristics
        );
        frame.render_widget(
            Paragraph::new(text).style(style),
            Rect::new(body.x, body.y + row as u16, body.width, 1),
        );
    }
}

pub(super) fn render_resource_strings(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    dialog: &super::analysis::AnalysisDialog,
) {
    use hiewbie_core::formats::StructureKind;
    use ratatui::layout::Margin;
    use ratatui::style::Color;
    use ratatui::text::{Line, Span};

    use super::render::{
        HEADER, dialog_surface_with_dimmed_shadow, nested_table_surface, popup, row,
    };

    let outer = popup(
        area,
        area.width.saturating_sub(8),
        area.height.saturating_sub(4),
    );
    let footer = Line::from(escaped_text(dialog.resource_filter.source())).centered();
    let content = nested_table_surface(frame, area, outer, Line::from("═   ID Lang"), footer)
        .inner(Margin::new(1, 0));
    if content.is_empty() {
        return;
    }
    let visible = usize::from(content.height);
    let first = dialog.selected.saturating_sub(visible.saturating_sub(1));
    for (line_index, (_, record)) in dialog
        .structure_rows(image)
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let StructureKind::ResourceString { id, language } = record.kind else {
            continue;
        };
        let row = row(content, line_index as u16);
        let value = escaped_text(&resource_string_preview(&record.detail));
        let id = id.to_string();
        let padding = " ".repeat(5usize.saturating_sub(id.len()));
        let columns = format!("{id} {language:04X} {value}");
        let line = Line::from(vec![Span::styled(padding, HEADER), Span::raw(columns)]);
        let style = if first + line_index == dialog.selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        if style == FOCUSED_ROW {
            let text = format!("{id:>5} {language:04X} {value}");
            frame.render_widget(Paragraph::new(text).style(style), row);
        } else {
            frame.render_widget(Paragraph::new(line).style(style), row);
        }
        // HIEW leaves the last interior cell unhighlighted on the selected row.
        let tail = if style == FOCUSED_ROW { HEADER } else { style };
        frame.render_widget(
            Paragraph::new(" ").style(tail),
            Rect::new(row.right(), row.y, 1, 1),
        );
    }

    if let Some(input) = &dialog.resource_filter_input {
        let field = dialog_surface_with_dimmed_shadow(
            frame,
            area,
            48,
            5,
            Line::from("Enter filter").centered(),
            PANEL,
        )
        .inner(Margin::new(1, 0));
        input.render(frame, field, dialog.help.is_none(), true);
        input.render_history(frame, area, &dialog.resource_filter_history);
    }
}

// The observed Western Windows list uses the Windows-1252 repertoire and
// shows one replacement cell per UTF-16 code unit. Shared records retain
// the complete decoded value for the structure browser and headless output.
fn resource_string_preview(value: &str) -> String {
    const WINDOWS_1252_EXTRAS: &str = "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ";
    let mut preview = String::new();
    for ch in value.chars() {
        if ch.is_ascii()
            || ('\u{00a0}'..='\u{00ff}').contains(&ch)
            || WINDOWS_1252_EXTRAS.contains(ch)
        {
            preview.push(ch);
        } else {
            preview.extend(std::iter::repeat_n('?', ch.len_utf16()));
        }
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::overlay_size;

    #[test]
    fn overlay_sizes_truncate_like_hiew() {
        for (len, text) in [
            (1, "0,000 Kb"),
            (288, "0,281 Kb"),
            (1536, "1,500 Kb"),
            (2047, "1,999 Kb"),
            (1_000_000, "976,562 Kb"),
            (5_243_003, "5,000 Mb"),
            (3 << 30, "3,000 Gb"),
        ] {
            assert_eq!(overlay_size(len), text);
        }
    }
}
