//! Native PE summary and section layout over the shared executable model.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{BinaryFormat, Executable};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;
use time::OffsetDateTime;

use super::header_cells::{Cell, DecoderColumn, HeaderWindow, INVALID, cell, join_column_rule};
use super::render::{FOCUSED_ROW, PANEL};
use super::{escaped_text, portable_header};

// HIEW 8.63 draws the summary as a 70-cell frame in a 74-cell panel with a dimmed shadow.
const SUMMARY_WIDTH: u16 = 74;
const LEFT_WIDTH: u16 = 32;
const RIGHT_WIDTH: u16 = 31;
const OVERLAY_LABEL_WIDTH: usize = 15;

pub(super) fn is_pe(image: &Executable) -> bool {
    matches!(image.format, BinaryFormat::Pe32 | BinaryFormat::Pe64)
}

pub(super) fn header_address(image: &Executable) -> Option<u64> {
    cell(image, "DOS.e_lfanew")?.value()
}

/// Whether the COFF and optional header flags that F2 lists are all stored
/// and valid.
pub(super) fn has_header_flags(image: &Executable) -> bool {
    [
        "COFF.Characteristics",
        "Optional.DllCharacteristics",
        "Optional.LoaderFlags",
    ]
    .into_iter()
    .all(|name| cell(image, name).is_some_and(|value| value.value().is_some()))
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

/// One half of a summary row: label, value and whether the value fails its
/// check (UX register HDR-05).
type SummaryCell = (&'static str, String, bool);

fn summary_rows(image: &Executable, utc: bool) -> Vec<[SummaryCell; 2]> {
    // A checked image lacks no summary field; a tolerant reading shows `??`
    // for the bytes that the file does not store.
    let value = |name| cell(image, name).unwrap_or_default();
    let show = |name, text: &dyn Fn(u64) -> String, width| {
        let value = value(name);
        let invalid = value.is_invalid();
        let text = match &value {
            Cell::Value(raw) | Cell::Invalid(raw) => text(*raw),
            Cell::Missing(_) => value.hex(width),
        };
        (text, invalid)
    };
    let hex = |name, width| show(name, &|raw| format!("{raw:0width$X}"), width);
    let decimal = |name| show(name, &|raw| raw.to_string(), 2);
    let version = |major, minor| {
        let (major, bad_major) = show(major, &|raw| raw.to_string(), 2);
        let (minor, bad_minor) = show(minor, &|raw| format!("{raw:02}"), 2);
        (format!("{major}.{minor}"), bad_major || bad_minor)
    };
    let wide = image.format == BinaryFormat::Pe64;
    let pointer = |name| {
        let (mut text, invalid) = show(
            name,
            &|raw| {
                if wide {
                    format!("{:08X}`{:08X}", raw >> 32, raw as u32)
                } else {
                    format!("{raw:08X}")
                }
            },
            if wide { 16 } else { 8 },
        );
        if wide && text.len() == 16 {
            text.insert(8, '`');
        }
        (text, invalid)
    };
    let cell_of = |label, (text, invalid): (String, bool)| (label, text, invalid);
    let named = |name, names: fn(u64) -> String| show(name, &names, 4);
    let both = |(left, bad_left): (String, bool), (right, bad_right): (String, bool), close| {
        (format!("{left}{close}{right}"), bad_left || bad_right)
    };
    // PE32 shows each reserve and commit pair on one row; PE32+ splits them.
    let reserve_commit = |reserve, commit| both(hex(reserve, 8), hex(commit, 8), "/");
    let base_of_data = if image.format == BinaryFormat::Pe32 {
        cell_of("Base of data", hex("Optional.BaseOfData", 8))
    } else {
        ("", String::new(), false)
    };
    let symbols = {
        let (text, invalid) = both(
            hex("COFF.PointerToSymbolTable", 8),
            hex("COFF.NumberOfSymbols", 8),
            "[",
        );
        (format!("{text}]"), invalid)
    };
    let stamp = show("COFF.TimeDateStamp", &|raw| timestamp(raw, utc), 8);
    let object = image.coff_object().is_some();
    let mut rows = vec![
        [
            cell_of("Count of sections", decimal("COFF.NumberOfSections")),
            cell_of("Machine", named("COFF.Machine", machine_name)),
        ],
        [
            cell_of("Symbol table", symbols),
            cell_of(if utc { "UTC" } else { "" }, stamp),
        ],
    ];
    if object {
        rows.push(if cell(image, "BigObj.Version").is_some() {
            [
                cell_of("Object version", hex("BigObj.Version", 4)),
                cell_of("Flags", hex("BigObj.Flags", 8)),
            ]
        } else {
            [
                cell_of(
                    "Size of optional header",
                    hex("COFF.SizeOfOptionalHeader", 4),
                ),
                cell_of("Flags", hex("COFF.Characteristics", 4)),
            ]
        });
        return rows;
    }
    rows.extend([
        [
            cell_of(
                "Size of optional header",
                hex("COFF.SizeOfOptionalHeader", 4),
            ),
            cell_of("Magic optional header", hex("Optional.Magic", 4)),
        ],
        [
            cell_of(
                "Linker version",
                version("Optional.MajorLinkerVersion", "Optional.MinorLinkerVersion"),
            ),
            cell_of(
                "OS version",
                version(
                    "Optional.MajorOperatingSystemVersion",
                    "Optional.MinorOperatingSystemVersion",
                ),
            ),
        ],
        [
            cell_of(
                "Image version",
                version("Optional.MajorImageVersion", "Optional.MinorImageVersion"),
            ),
            cell_of(
                "Subsystem version",
                version(
                    "Optional.MajorSubsystemVersion",
                    "Optional.MinorSubsystemVersion",
                ),
            ),
        ],
        [
            cell_of("Entry point", hex("Optional.AddressOfEntryPoint", 8)),
            cell_of("Size of code", hex("Optional.SizeOfCode", 8)),
        ],
        [
            cell_of(
                "Size of init data",
                hex("Optional.SizeOfInitializedData", 8),
            ),
            cell_of(
                "Size of uninit data",
                hex("Optional.SizeOfUninitializedData", 8),
            ),
        ],
        [
            cell_of("Size of image", hex("Optional.SizeOfImage", 8)),
            cell_of("Size of header", hex("Optional.SizeOfHeaders", 8)),
        ],
        [
            cell_of("Base of code", hex("Optional.BaseOfCode", 8)),
            base_of_data,
        ],
        [
            cell_of("Image base", pointer("Optional.ImageBase")),
            cell_of("Subsystem", named("Optional.Subsystem", subsystem_name)),
        ],
        [
            cell_of("Section alignment", hex("Optional.SectionAlignment", 8)),
            cell_of("File alignment", hex("Optional.FileAlignment", 8)),
        ],
    ]);
    if wide {
        rows.extend([
            [
                cell_of("Stack", pointer("Optional.SizeOfStackReserve")),
                cell_of("Heap", pointer("Optional.SizeOfHeapReserve")),
            ],
            [
                cell_of("Stack commit", pointer("Optional.SizeOfStackCommit")),
                cell_of("Heap commit", pointer("Optional.SizeOfHeapCommit")),
            ],
        ]);
    } else {
        rows.push([
            cell_of(
                "Stack",
                reserve_commit("Optional.SizeOfStackReserve", "Optional.SizeOfStackCommit"),
            ),
            cell_of(
                "Heap",
                reserve_commit("Optional.SizeOfHeapReserve", "Optional.SizeOfHeapCommit"),
            ),
        ]);
    }
    // Below the entry point, which is an RVA here.
    let relative = |code: u64| {
        let base = image.image_base.map_or(0, |base| base.get());
        format!("{:08X}", code.wrapping_sub(base))
    };
    if let Some(descriptor) = portable_header::descriptor_rows(image, relative) {
        let entry = rows.iter().position(|row| row[0].0 == "Entry point");
        rows.insert(entry.map_or(rows.len(), |index| index + 1), descriptor);
    }
    rows.push([
        cell_of("Checksum", hex("Optional.CheckSum", 8)),
        cell_of("Number of dirs", decimal("Optional.NumberOfRvaAndSizes")),
    ]);
    rows
}

pub(super) fn render_summary(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    utc: bool,
    decoder: &str,
) {
    let rows = summary_rows(image, utc);
    let row_count = rows.len() as u16;
    let overlay = overlay_row(image);
    let body = HeaderWindow {
        width: SUMMARY_WIDTH,
        rows: row_count + u16::from(overlay.is_some()),
        title: ratatui::text::Line::default(),
        label: "Decoder",
        decoder,
        column: DecoderColumn::Start(1 + OVERLAY_LABEL_WIDTH as u16),
    }
    .render(frame, area);
    if body.width >= 1 + LEFT_WIDTH + 3 + RIGHT_WIDTH {
        for (
            index,
            [
                (left, left_value, left_bad),
                (right, right_value, right_bad),
            ],
        ) in rows.into_iter().take(usize::from(body.height)).enumerate()
        {
            let y = body.y + index as u16;
            summary_column(
                frame,
                body.x + 1,
                y,
                LEFT_WIDTH,
                left,
                &left_value,
                left_bad,
            );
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
                right_bad,
            );
            if index + 1 == usize::from(row_count) {
                join_column_rule(frame, body.x + LEFT_WIDTH + 2, y);
            }
        }
        // The overlay takes both columns.
        if let Some((row, invalid)) = &overlay
            && let y = body.y.saturating_add(row_count)
            && y < body.bottom()
        {
            let (label, value) = row.split_at(OVERLAY_LABEL_WIDTH.min(row.len()));
            let value_style = if *invalid { PANEL.fg(INVALID) } else { PANEL };
            frame.render_widget(
                Paragraph::new(ratatui::text::Line::from(vec![
                    ratatui::text::Span::raw(label.to_owned()),
                    ratatui::text::Span::styled(value.to_owned(), value_style),
                ]))
                .style(PANEL),
                Rect::new(body.x + 1, y, body.width - 1, 1),
            );
        }
    } else {
        let rows = rows
            .into_iter()
            .flatten()
            .filter(|(label, value, _)| !label.is_empty() || !value.is_empty());
        let lines: Vec<_> = rows
            .map(|(label, value, invalid)| (label.to_owned(), value, invalid))
            .chain(
                overlay
                    .into_iter()
                    .map(|(row, invalid)| (String::new(), row, invalid)),
            )
            .collect();
        for (index, (label, value, invalid)) in
            lines.iter().take(usize::from(body.height)).enumerate()
        {
            summary_column(
                frame,
                body.x,
                body.y + index as u16,
                body.width,
                label,
                value,
                *invalid,
            );
        }
    }
}

/// The Overlay row: its text, and whether a value it needs fails its check.
type OverlayRow = (String, bool);

fn overlay_text(end: u64, len: u64) -> String {
    format!(
        "{:<OVERLAY_LABEL_WIDTH$}{end:08X}[{len:08X}/{len}/{}]",
        "Overlay",
        overlay_size(len)
    )
}

/// The bytes after the last stored section, as HIEW 8.63 reports them.
/// HIEW rounds each stored size up to the file alignment first.
fn overlay_row(image: &Executable) -> Option<OverlayRow> {
    if image.coff_object().is_some() {
        return None;
    }
    if image.inspection.is_some() {
        return inspected_overlay_row(image);
    }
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
    Some((overlay_text(end, len), false))
}

/// The Overlay row over a tolerant reading (UX register HDR-07): HIEW's row
/// when every section header that it needs is stored, `????????[????????]`
/// when one is missing, never HIEW's zeros, and red digits when a value it
/// needs fails its check.
fn inspected_overlay_row(image: &Executable) -> Option<OverlayRow> {
    let unknown = |invalid| {
        Some((
            format!("{:<OVERLAY_LABEL_WIDTH$}????????[????????]", "Overlay"),
            invalid,
        ))
    };
    let count = cell(image, "COFF.NumberOfSections")?;
    let mut invalid = count.is_invalid();
    let (Cell::Value(declared) | Cell::Invalid(declared)) = count else {
        return unknown(false);
    };
    let sections = super::te_header::sections(image);
    if declared != 0 && sections.is_empty() {
        // The table's place is not known.
        return unknown(invalid);
    }
    let alignment = cell(image, "Optional.FileAlignment");
    let mut end = None;
    for section in &sections {
        let (Cell::Value(size) | Cell::Invalid(size)) = section.raw_size.clone() else {
            return unknown(invalid);
        };
        if size == 0 {
            continue;
        }
        let (Cell::Value(pointer) | Cell::Invalid(pointer)) = section.pointer.clone() else {
            return unknown(invalid);
        };
        let Some(alignment @ (Cell::Value(align) | Cell::Invalid(align))) = &alignment else {
            return unknown(invalid);
        };
        invalid |=
            section.raw_size.is_invalid() || section.pointer.is_invalid() || alignment.is_invalid();
        let size = if *align > 1 {
            size.checked_next_multiple_of(*align)
        } else {
            Some(size)
        };
        let Some(section_end) = size.and_then(|size| pointer.checked_add(size)) else {
            return unknown(true);
        };
        end = end.max(Some(section_end));
    }
    let end = end?;
    let file_end = image.slice.offset.get().checked_add(image.slice.len)?;
    let len = file_end.checked_sub(end).filter(|len| *len != 0)?;
    Some((overlay_text(end, len), invalid))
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

fn summary_column(
    frame: &mut Frame<'_>,
    x: u16,
    y: u16,
    width: u16,
    label: &str,
    value: &str,
    invalid: bool,
) {
    let value_style = if invalid { PANEL.fg(INVALID) } else { PANEL };
    let value_width = (value.chars().count() as u16).min(width);
    let label_width = width.saturating_sub(value_width + 1);
    frame.render_widget(
        Paragraph::new(label).style(PANEL),
        Rect::new(x, y, label_width, 1),
    );
    frame.render_widget(
        Paragraph::new(value).right_aligned().style(value_style),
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
    // A tolerant reading lists the stored headers with `??` and failing
    // values in their color, and maps none of them (HDR-05).
    if image.inspection.is_some() {
        let rows = super::te_header::sections(image);
        for (row, (index, section)) in rows
            .iter()
            .enumerate()
            .skip(start)
            .take(visible)
            .enumerate()
        {
            let style = style(index);
            let name = section_name(&section.name);
            let mut spans = vec![ratatui::text::Span::raw(format!("{:>5} {name}", index + 1))];
            for value in [
                &section.virtual_size,
                &section.rva,
                &section.raw_size,
                &section.pointer,
                &section.flags,
            ] {
                spans.push(ratatui::text::Span::raw(" "));
                let text = value.hex(8);
                spans.push(if value.is_invalid() {
                    ratatui::text::Span::styled(text, style.fg(INVALID))
                } else {
                    ratatui::text::Span::raw(text)
                });
            }
            frame.render_widget(
                Paragraph::new(ratatui::text::Line::from(spans)).style(style),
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
        let name = section_name(&section.name);
        let text = format!(
            "{:>5}{marker}{name} {:08X} {:08X} {:08X} {:08X} {:08X}",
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

/// A section name in the eight cells of its column. The bytes of an unprintable
/// name can need more cells, and then the name ends in `►`.
pub(super) fn section_name(name: &str) -> String {
    const CELLS: usize = 8;
    let mut name = escaped_text(name);
    if let Some((at, _)) = name.char_indices().nth(CELLS) {
        let last = name[..at].char_indices().next_back();
        name.truncate(last.map_or(0, |(at, _)| at));
        name.push('►');
    }
    format!("{name:<CELLS$}")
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
