//! Native NetWare summary and flags panels.

use hiewbie_core::FileOffset;
use hiewbie_core::codepage::pc_glyph;
use hiewbie_core::formats::{BinaryFormat, Executable, FileRange, NetWareHeader, NetWareVersion};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::escaped_text;
use super::render::{PANEL, dialog_surface_with_dimmed_shadow, render_header_columns_with_widths};

fn field(image: &Executable, name: &str) -> u64 {
    image
        .fields
        .iter()
        .find(|field| field.name.strip_prefix("NetWare.") == Some(name))
        .map_or(0, |field| field.value)
}

fn visible_version(image: &Executable, mut version: NetWareVersion) -> Option<NetWareVersion> {
    // The HIEW summary reads this prefix. The checked header fields expose
    // the complete values to the field browser and CLI.
    const SUMMARY_END: u64 = 0xc2;

    let start = image
        .fields
        .iter()
        .find(|field| field.name == "NetWare.ProductVersion.Major")?
        .range
        .offset
        .get();
    if start > SUMMARY_END {
        return None;
    }

    for (index, word) in [
        &mut version.major,
        &mut version.minor,
        &mut version.revision,
        &mut version.year,
        &mut version.month,
    ]
    .into_iter()
    .enumerate()
    {
        let visible_bytes = SUMMARY_END.saturating_sub(start + index as u64 * 4).min(4);
        let mut bytes = word.to_le_bytes();
        bytes[visible_bytes as usize..].fill(0);
        *word = u32::from_le_bytes(bytes);
    }
    Some(version)
}

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    module: &NetWareHeader,
    cursor: FileOffset,
) {
    let version = module
        .product_version
        .and_then(|version| visible_version(image, version));
    let height = 15 + u16::from(version.is_some());
    let body = dialog_surface_with_dimmed_shadow(frame, area, 74, height, "", PANEL);
    let texts = [
        ("Description", &module.description),
        ("Screen name", &module.screen_name),
        ("Thread name", &module.thread_name),
    ];
    for (row, (label, text)) in texts.into_iter().take(usize::from(body.height)).enumerate() {
        frame.render_widget(
            Paragraph::new(format!(" {label}: {}", escaped_text(text))).style(PANEL),
            Rect::new(body.x, body.y + row as u16, body.width, 1),
        );
    }
    if let Some(version) = version
        && body.height > 3
    {
        let revision = if version.revision == 0 {
            '0'
        } else {
            pc_glyph((version.revision as u8).wrapping_add(b'b'))
        };
        // HIEW 8.63 renders zero in the day position. The field browser
        // retains the actual stored day.
        let line = format!(
            " Version:    {:>2}.{:02}.{revision} ( 0/{:02}/{:>4})",
            version.major, version.minor, version.month, version.year
        );
        frame.render_widget(
            Paragraph::new(line).style(PANEL),
            Rect::new(body.x, body.y + 3, body.width, 1),
        );
    }
    let value = |name| field(image, name);
    let size = |offset, count| format!("{:08X}[{:>9}]", value(offset), value(count));
    let payload = |offset, count, range: Option<FileRange>| {
        let marker = if range.is_some_and(|range| range.contains(cursor)) {
            "*"
        } else {
            ""
        };
        format!("{marker}{}", size(offset, count))
    };
    let procedure = |name, destination: Option<FileOffset>| {
        let relative = value(name);
        let file = destination.map_or_else(
            || "--------".to_owned(),
            |file| format!("{:08X}", file.get()),
        );
        format!("{relative:08X}({file})")
    };
    let module_type = match image.format {
        BinaryFormat::Lan => "LAN driver",
        BinaryFormat::Dsk => "Disk driver",
        _ => "Generic NLM",
    };
    let rows = [
        [
            ("Name", escaped_text(&module.module_name)),
            ("Module version", format!("{:08X}", value("Version"))),
        ],
        [
            ("Type", module_type.to_owned()),
            ("Unload", procedure("CheckUnloadCodeOffset", module.unload)),
        ],
        [
            (
                "Start",
                procedure(
                    "EntryCodeOffset",
                    image.entry.and_then(|entry| image.va_to_file(entry).ok()),
                ),
            ),
            ("Exit", procedure("ExitCodeOffset", module.exit)),
        ],
        [
            ("Stack allocation", value("StackSize").to_string()),
            ("Size of uninit data", module.bss_size.to_string()),
        ],
        [
            ("Code", payload("CodeOffset", "CodeSize", module.code)),
            ("Data", payload("DataOffset", "DataSize", module.data)),
        ],
        [
            (
                "Custom",
                payload("CustomOffset", "CustomSize", module.custom),
            ),
            ("Autoload", size("DependencyOffset", "DependencyCount")),
        ],
        [
            ("Fixup", size("FixupOffset", "FixupCount")),
            ("Public", size("DebugOffset", "DebugCount")),
        ],
        [
            (
                "Import",
                size("ExternalReferenceOffset", "ExternalReferenceCount"),
            ),
            ("Export", size("PublicOffset", "PublicCount")),
        ],
    ];
    let header = (3 + u16::from(version.is_some())).min(body.height);
    render_header_columns_with_widths(
        frame,
        Rect::new(body.x, body.y + header, body.width, body.height - header),
        rows,
        31,
        32,
    );
}

pub(super) fn render_flags(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, 32, 10, "", PANEL);
    let flags = field(image, "Flags");
    let lines = std::iter::once(Line::raw(format!("  Module flags: {flags:08X}")))
        .chain(
            [
                "Reentrant",
                "Multiple",
                "Syncronize",
                "Pseudopreemption",
                "OS domain",
            ]
            .into_iter()
            .enumerate()
            .map(|(bit, label)| {
                let flag = if flags & (1 << bit) == 0 { "No" } else { "Yes" };
                Line::raw(format!(" {bit}: {label:<16} :{flag}"))
            }),
        )
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines).style(PANEL), body);
}
