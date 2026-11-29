//! Native PE summary and section layout over the shared executable model.

use hiewbie_core::formats::{BinaryFormat, Executable};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{Block, Paragraph};
use time::OffsetDateTime;

use super::escaped_text;
use super::render::{FOCUSED_ROW, PANEL, dialog_surface};

pub(super) const SUMMARY_LABELS: [&str; 12] = [
    "Help", "Flags", "Edit", "GoHdr", "Entry", "ObjTbl", "Import", "OldHdr", "Export", "Dir",
    "Tls", "Resour",
];
pub(super) const SUMMARY_UNAVAILABLE: &[usize] = &[2, 3, 8, 11];
pub(super) const SECTION_LABELS: [&str; 10] = [
    "Help", "Flags", "Edit", "Add", "RVA", "Offset", "Clear", "Delete", "Update", "",
];
pub(super) const SECTION_UNAVAILABLE: &[usize] = &[2, 3, 4, 5, 6, 7, 8, 9];

const PANEL_WIDTH: u16 = 75;
const COLUMN_WIDTH: u16 = 32;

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

fn summary_rows(image: &Executable, utc: bool) -> [[(&'static str, String); 2]; 14] {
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
    let machine = match value("COFF.Machine") {
        0x014c => "I386".into(),
        0x8664 => "AMD64".into(),
        0x01c0 => "ARM".into(),
        0x01c2 => "THUMB".into(),
        0x01c4 => "ARMNT".into(),
        0xaa64 => "ARM64".into(),
        machine => format!("{machine:04X}"),
    };
    let subsystem = match value("Optional.Subsystem") {
        0 => "Unknown".into(),
        1 => "Native".into(),
        2 => "Windows".into(),
        3 => "Console".into(),
        5 => "OS/2 Console".into(),
        7 => "POSIX Console".into(),
        9 => "Windows CE".into(),
        10 => "EFI Application".into(),
        11 => "EFI Boot Service".into(),
        12 => "EFI Runtime Driver".into(),
        13 => "EFI ROM".into(),
        14 => "Xbox".into(),
        16 => "Windows Boot".into(),
        subsystem => format!("{subsystem:04X}"),
    };
    let base_of_data = if image.format == BinaryFormat::Pe32 {
        ("Base of data", hex("Optional.BaseOfData", 8))
    } else {
        ("", String::new())
    };
    [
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
            ("", timestamp(value("COFF.TimeDateStamp"), utc)),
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
        [
            ("Stack", pointer("Optional.SizeOfStackReserve")),
            ("Heap", pointer("Optional.SizeOfHeapReserve")),
        ],
        [
            ("Stack commit", pointer("Optional.SizeOfStackCommit")),
            ("Heap commit", pointer("Optional.SizeOfHeapCommit")),
        ],
        [
            ("Checksum", hex("Optional.CheckSum", 8)),
            ("Number of dirs", decimal("Optional.NumberOfRvaAndSizes")),
        ],
    ]
}

pub(super) fn render_summary(frame: &mut Frame<'_>, area: Rect, image: &Executable, utc: bool) {
    let body = dialog_surface(frame, area, PANEL_WIDTH, 18, "", PANEL);
    let rows = summary_rows(image, utc);
    if body.width >= 69 {
        for (index, [(left, left_value), (right, right_value)]) in
            rows.into_iter().take(usize::from(body.height)).enumerate()
        {
            let y = body.y + index as u16;
            summary_column(frame, body.x + 1, y, COLUMN_WIDTH, left, &left_value);
            frame.render_widget(
                Paragraph::new("│").style(PANEL),
                Rect::new(body.x + 34, y, 1, 1),
            );
            summary_column(frame, body.x + 36, y, COLUMN_WIDTH, right, &right_value);
        }
    } else {
        let rows = rows
            .into_iter()
            .flatten()
            .filter(|(label, value)| !label.is_empty() || !value.is_empty());
        for (index, (label, value)) in rows.take(usize::from(body.height)).enumerate() {
            summary_column(
                frame,
                body.x,
                body.y + index as u16,
                body.width,
                label,
                &value,
            );
        }
    }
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

pub(super) fn render_sections(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
) {
    // Region zero covers the image headers. Object table rows are section records only.
    let sections = image.regions.get(1..).unwrap_or_default();
    let height = (sections.len() + 5).clamp(7, 21) as u16;
    let body = dialog_surface(frame, area, PANEL_WIDTH, height, " Object table ", PANEL);
    if body.height == 0 {
        return;
    }
    table_row(
        frame,
        body,
        0,
        [
            "#", "Name", "VirtSize", "RVA", "PhysSize", "Offset", "Flags",
        ],
        PANEL,
    );
    let visible = usize::from(body.height - 1);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    let base = image.image_base.map_or(0, |base| base.get());
    let flags = image
        .fields
        .iter()
        .filter(|field| {
            field.name.starts_with("Section[") && field.name.ends_with(".Characteristics")
        })
        .skip(start);
    for (row, (section, flags)) in sections
        .iter()
        .skip(start)
        .zip(flags)
        .take(visible)
        .enumerate()
    {
        let index = start + row;
        let cells = [
            format!("{}", index + 1),
            escaped_text(&section.name),
            format!("{:08X}", section.memory_size),
            section
                .address
                .get()
                .checked_sub(base)
                .map_or_else(|| "-".to_owned(), |rva| format!("{rva:08X}")),
            format!("{:08X}", section.file.len),
            format!("{:08X}", section.file.offset.get()),
            format!("{:08X}", flags.value),
        ];
        let style = if index == selected {
            FOCUSED_ROW
        } else {
            PANEL
        };
        table_row(
            frame,
            body,
            row as u16 + 1,
            cells.each_ref().map(String::as_str),
            style,
        );
    }
}

fn table_row(frame: &mut Frame<'_>, body: Rect, row: u16, cells: [&str; 7], style: Style) {
    let y = body.y + row;
    frame.render_widget(
        Block::default().style(style),
        Rect::new(body.x, y, body.width, 1),
    );
    let mut x = body.x.saturating_add(1);
    for (index, (text, width)) in cells.into_iter().zip([4, 10, 8, 8, 8, 8, 8]).enumerate() {
        let available = body.right().saturating_sub(x);
        if available == 0 {
            break;
        }
        let cell = Paragraph::new(text).style(style);
        let cell = if index == 1 {
            cell
        } else {
            cell.right_aligned()
        };
        frame.render_widget(cell, Rect::new(x, y, width.min(available), 1));
        x += width + 1;
    }
}
