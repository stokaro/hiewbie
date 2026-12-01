//! NE summary and segment table over validated loader metadata.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{Executable, NeAddress, NeHeader};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::render::{
    FOCUSED_ROW, HEADER, PANEL, dialog_surface_with_dimmed_shadow, nested_table_surface, popup,
    render_header_columns,
};

pub(super) fn current_segment(image: &Executable, cursor: FileOffset) -> Option<usize> {
    let address = NeAddress::from_packed(image.file_to_va(cursor).ok()?)?;
    Some(usize::from(address.segment - 1))
}

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    header: NeHeader,
    selected: Option<usize>,
    cursor: FileOffset,
) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, 76, 17, "", PANEL);
    let fields = |name| {
        image
            .fields
            .iter()
            .find(|field| field.name.strip_prefix("NE.") == Some(name))
            .map_or(0, |field| field.value)
    };
    let decimal = |name| fields(name).to_string();
    let word = |name| format!("{:04X}", fields(name));
    let dword = |name| format!("{:08X}", fields(name));
    let table = |name| {
        let relative = fields(name);
        let absolute = if relative == 0 {
            0
        } else {
            header.header.offset.get() + relative
        };
        format!("{relative:04X}/{absolute:08X}")
    };
    let os = fields("TargetOS");
    let system = match os {
        1 => "OS/2",
        2 => "Windows",
        3 => "DOS4",
        4 => "Win386",
        _ => "Unknown",
    };
    let flags = fields("Flags");
    let rows = [
        [
            ("Count of file segments", decimal("SegmentCount")),
            ("OS type", format!("({os:04X}) {system:>10}")),
        ],
        [
            ("Segment alignment shift", decimal("SectorShift")),
            (
                "Linker version",
                format!("{}.{:02}", fields("LinkerMajor"), fields("LinkerMinor")),
            ),
        ],
        [
            (
                "CS:IP setting",
                format!("{}:{}", word("InitialCS"), word("InitialIP")),
            ),
            ("Checksum", dword("Checksum")),
        ],
        [
            (
                "SS:SP setting",
                format!("{}:{}", word("InitialSS"), word("InitialSP")),
            ),
            (
                "Flags (Prog Appl Other)",
                format!(
                    "{:02X} {:02X} {:02X}",
                    flags & 0xff,
                    flags >> 8,
                    fields("AdditionalFlags")
                ),
            ),
        ],
        [
            ("Heap allocation", word("InitialHeap")),
            ("Automatic data seg.number", decimal("AutomaticDataSegment")),
        ],
        [
            ("Stack allocation", word("InitialStackSize")),
            ("Count of moveable entries", decimal("MovableEntryCount")),
        ],
        [
            ("Segment table", table("SegmentTableOffset")),
            ("", String::new()),
        ],
        [
            ("Resource table", table("ResourceTableOffset")),
            ("Count of resources", decimal("ResourceCount")),
        ],
        [
            ("Resident Names", table("ResidentNameOffset")),
            ("", String::new()),
        ],
        [
            ("Module Reference", table("ModuleReferenceOffset")),
            ("Entries in Module Reference", decimal("ModuleCount")),
        ],
        [
            ("Imported Names", table("ImportedNameOffset")),
            ("", String::new()),
        ],
        [
            ("Entry table", table("EntryTableOffset")),
            ("Bytes in Entry Table", decimal("EntryTableSize")),
        ],
        [
            ("Non-resident Names", dword("NonresidentNameOffset")),
            ("Size of non-res.name", word("NonresidentNameSize")),
        ],
    ];
    render_header_columns(frame, body, rows);
    if let Some(selected) = selected {
        render_segments(frame, area, body, image, selected, cursor);
    }
}

fn render_segments(
    frame: &mut Frame<'_>,
    area: Rect,
    summary: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    let width = 72;
    let outer = Rect::new(
        popup(area, width, 0).x,
        summary.y.saturating_add(1),
        width.min(area.width),
        summary.height.saturating_add(2),
    );
    let body = nested_table_surface(
        frame,
        area,
        outer,
        Line::from("═  Number  Type   Area in file    Sect Imge Aloc yyydvvURopsmiM.D"),
        if current_segment(image, cursor).is_some() {
            Line::default()
        } else {
            Line::from("═ Offset out ")
        },
    );
    let visible = usize::from(body.height);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    for (index, (segment, region)) in image
        .ne_segments()
        .iter()
        .zip(&image.regions)
        .enumerate()
        .skip(start)
        .take(visible)
    {
        let ordinal = index + 1;
        let segment_type = if region.executable { "CODE" } else { "DATA" };
        let offset = region.file.offset.get();
        let declared_end = if segment.sector == 0 {
            0
        } else {
            offset.saturating_add(segment.declared_len())
        };
        let flags: String = (0..16)
            .rev()
            .map(|bit| {
                if segment.flags & (1 << bit) != 0 {
                    'x'
                } else {
                    '.'
                }
            })
            .collect();
        let text = format!(
            "{ordinal:>4}/{ordinal:04X} {segment_type} {offset:08X}-{declared_end:08X} {:04X} {:04X} {:04X} {flags}",
            segment.sector, segment.image_len, segment.minimum_allocation,
        );
        let y = body.y + (index - start) as u16;
        if index == selected {
            frame.render_widget(
                Paragraph::new(text).style(FOCUSED_ROW),
                Rect::new(body.x.saturating_add(1), y, body.width.saturating_sub(2), 1),
            );
        } else {
            let visible = text.trim_start();
            let prefix = (text.len() - visible.len() + 1) as u16;
            frame.render_widget(
                Paragraph::new(visible).style(HEADER.fg(Color::Blue)),
                Rect::new(
                    body.x.saturating_add(prefix),
                    y,
                    body.width.saturating_sub(prefix),
                    1,
                ),
            );
        }
    }
}
