//! NE summary and segment table over validated loader metadata.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{Executable, NeAddress, NeHeader, NeSelfLoader};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::render::{
    FOCUSED_ROW, HEADER, PANEL, dialog_surface_with_dimmed_shadow, nested_table_surface, popup,
    render_header_columns, render_legacy_name_list,
};

pub(super) fn current_segment(image: &Executable, cursor: FileOffset) -> Option<usize> {
    let address = image
        .file_to_va(cursor)
        .ok()
        .and_then(NeAddress::from_packed)
        .or_else(|| stored_iterated_address(image, cursor))?;
    Some(usize::from(address.segment - 1))
}

// Hex displays the packed stream at the original ordinal and stored-byte offset.
// The expanded address space remains separate from the raw Hex view.
pub(super) fn stored_iterated_address(image: &Executable, cursor: FileOffset) -> Option<NeAddress> {
    image.ne?;
    let source = image
        .compressed_sections()
        .iter()
        .find(|section| section.payload.contains(cursor))?;
    Some(NeAddress {
        segment: u16::try_from(source.index).ok()?,
        offset: u16::try_from(cursor.get() - source.payload.offset.get()).ok()?,
    })
}

pub(super) fn stored_iterated_entry(image: &Executable) -> Option<FileOffset> {
    let address = image.ne?.entry?;
    let source = image
        .compressed_sections()
        .iter()
        .find(|section| section.index == usize::from(address.segment))?;
    let offset = u64::from(address.offset);
    if offset >= source.payload.len || offset >= source.decoded_len {
        return None;
    }
    Some(FileOffset::new(source.payload.offset.get() + offset))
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
    let fields = |name| field(image, name);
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
    let os = header.target_os.map_or_else(
        || "Not recorded".to_owned(),
        |os| {
            let system = match os {
                1 => "OS/2",
                2 => "Windows",
                3 => "DOS4",
                4 => "Win386",
                _ => {
                    let numeric = format!("({os})");
                    return format!("({os:04X}) {numeric:>10}");
                }
            };
            format!("({os:04X}) {system:>10}")
        },
    );
    let flags = fields("Flags");
    let other = optional_field(image, "AdditionalFlags")
        .map_or_else(|| "--".into(), |value| format!("{value:02X}"));
    let resources = optional_field(image, "ResourceCount")
        .map_or_else(|| "--".into(), |value| value.to_string());
    let alignment = optional_field(image, "SectorShift")
        .map_or_else(|| "9 def.".into(), |shift| shift.to_string());
    let movable = optional_field(image, "MovableEntryCount")
        .map_or_else(|| "--".into(), |count| count.to_string());
    let rows = [
        [
            ("Count of file segments", decimal("SegmentCount")),
            ("OS type", os),
        ],
        [
            ("Segment alignment shift", alignment),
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
                format!("{:02X} {:02X} {other}", flags & 0xff, flags >> 8,),
            ),
        ],
        [
            ("Heap allocation", word("InitialHeap")),
            ("Automatic data seg.number", decimal("AutomaticDataSegment")),
        ],
        [
            ("Stack allocation", word("InitialStackSize")),
            ("Count of moveable entries", movable),
        ],
        [
            ("Segment table", table("SegmentTableOffset")),
            ("", String::new()),
        ],
        [
            ("Resource table", table("ResourceTableOffset")),
            ("Count of resources", resources),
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

fn field(image: &Executable, name: &str) -> u64 {
    optional_field(image, name).unwrap_or(0)
}

fn optional_field(image: &Executable, name: &str) -> Option<u64> {
    image
        .fields
        .iter()
        .find(|field| field.name.strip_prefix("NE.") == Some(name))
        .map(|field| field.value)
}

pub(super) fn render_flags(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, 61, 21, "", PANEL);
    let flags = field(image, "Flags");
    let program = flags & 0xff;
    let application = flags >> 8;
    let other = optional_field(image, "AdditionalFlags");
    let dgroup = program & 3;
    let isa = (program >> 4) & 7;
    let app_type = application & 7;
    let option = |value, description: Option<&str>| {
        description.map_or_else(|| format!("({value})"), str::to_owned)
    };
    let yes_no = |byte: u64, bit: u8| if byte & (1 << bit) != 0 { "Yes" } else { "No" };
    let lines = [
        format!(" 000C:         Program flags: {program:02X}"),
        format!(
            " 0-1: DGROUP             ({dgroup}): {}",
            option(
                dgroup,
                match dgroup {
                    0 => Some("None"),
                    1 => Some("Single shared"),
                    2 => Some("Multiple (unshared)"),
                    _ => None,
                }
            )
        ),
        format!("   2: Global initialization : {}", yes_no(program, 2)),
        format!("   3: Protected mode only   : {}", yes_no(program, 3)),
        format!(
            " 4-6: Instructions       ({isa}): {}",
            option(
                isa,
                match isa {
                    1 => Some("8086"),
                    2 => Some("80286"),
                    4 => Some("80386"),
                    _ => None,
                }
            )
        ),
        format!("   7: 80x87 instructions    : {}", yes_no(program, 7)),
        format!(" 000D:    Applications flags: {application:02X}"),
        format!(
            " 0-2: Application type   ({app_type}): {}",
            option(
                app_type,
                match app_type {
                    1 => Some("Full screen"),
                    2 => Some("Compatible with P.M. API"),
                    3 => Some("Uses P.M. API"),
                    _ => None,
                }
            )
        ),
        format!("   3: Family application    : {}", yes_no(application, 3)),
        format!("   5: Errors in image       : {}", yes_no(application, 5)),
        format!("   6: Non-conforming program: {}", yes_no(application, 6)),
        format!(
            "   7: Module type           : {}",
            if application & 0x80 == 0 {
                "Application"
            } else {
                "DLL or driver"
            }
        ),
    ];
    let mut lines = lines.into_iter().map(Line::raw).collect::<Vec<_>>();
    if let Some(other) = other {
        lines.extend(
            [
                format!(" 0037:           Other flags: {other:02X}"),
                format!("   0: Support long filenames: {}", yes_no(other, 0)),
                format!("   1: 2.X protected mode    : {}", yes_no(other, 1)),
                format!("   2: 2.X proportional font : {}", yes_no(other, 2)),
                format!("   3: Gangload area         : {}", yes_no(other, 3)),
            ]
            .into_iter()
            .map(Line::raw),
        );
    } else {
        lines.push(Line::raw("                 Other flags: --"));
    }
    frame.render_widget(Paragraph::new(lines).style(PANEL), body);
}

pub(super) fn render_self_loader(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    loader: NeSelfLoader,
) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, 34, 18, "", PANEL);
    let word = |index: usize| format!("{:04X}", loader.words[index]);
    let pointer = |index: usize, target: Option<FileOffset>| {
        target
            .and_then(|offset| image.file_to_va(offset).ok())
            .and_then(NeAddress::from_packed)
            .map_or_else(
                || {
                    format!(
                        "{:04X}:{:04X}",
                        loader.words[index + 1],
                        loader.words[index]
                    )
                },
                |address| address.to_string(),
            )
    };
    let rows = [
        ("Version", word(0)),
        ("(reserved)", word(1)),
        ("Startup", pointer(2, loader.startup)),
        ("Reload", pointer(4, loader.reload)),
        ("(reserved)", word(6)),
        ("(reserved)", word(7)),
        ("Memory alloc", pointer(8, None)),
        ("Entry", pointer(10, None)),
        ("Exit", pointer(12, loader.exit)),
        ("(reserved)", word(14)),
        ("(reserved)", word(15)),
        ("(reserved)", word(16)),
        ("(reserved)", word(17)),
        ("Set-owner", pointer(18, None)),
    ];
    let lines = rows
        .into_iter()
        .map(|(name, value)| Line::raw(format!(" {name:<16}{value:>10} ")))
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines).style(PANEL), body);
}

pub(super) fn render_modules(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
) {
    render_legacy_name_list(
        frame,
        area,
        " Module reference ",
        image.ne_modules().iter().map(String::as_str),
        selected,
    );
}
