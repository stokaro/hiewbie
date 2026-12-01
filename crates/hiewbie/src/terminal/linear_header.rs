//! LE/LX summary and nested object table over checked executable metadata.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{BinaryFormat, Executable};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::render::{
    FOCUSED_ROW, HEADER, PANEL, dialog_surface_with_dimmed_shadow, nested_table_surface, popup,
};

const WIDTH: u16 = 76;
const HEIGHT: u16 = 20;

pub(super) fn is_linear(image: &Executable) -> bool {
    matches!(image.format, BinaryFormat::Le | BinaryFormat::Lx)
}

pub(super) fn signature_offset(image: &Executable) -> Option<FileOffset> {
    let name = match image.format {
        BinaryFormat::Le => "LE.Signature",
        BinaryFormat::Lx => "LX.Signature",
        _ => return None,
    };
    image
        .fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.range.offset)
}

pub(super) fn current_object(image: &Executable, cursor: FileOffset) -> Option<usize> {
    let address = image.file_to_va(cursor).ok()?.get();
    image
        .linear_objects()
        .iter()
        .position(|object| address >= object.address && address - object.address < object.size)
}

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: Option<usize>,
    cursor: FileOffset,
) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, WIDTH, HEIGHT, "", PANEL);
    let fields = |name| {
        let prefix = match image.format {
            BinaryFormat::Le => "LE.",
            _ => "LX.",
        };
        image
            .fields
            .iter()
            .find(|field| field.name.strip_prefix(prefix) == Some(name))
            .map_or(0, |field| field.value)
    };
    let header = signature_offset(image).map_or(0, FileOffset::get);
    let hex = |name| format!("{:08X}", fields(name));
    let decimal = |name| fields(name).to_string();
    let pair =
        |left, right, separator| format!("{:08X}{separator}{:08X}", fields(left), fields(right));
    let table = |name| {
        let relative = fields(name);
        let absolute = if relative == 0 { 0 } else { header + relative };
        format!("{relative:08X}/{absolute:08X}")
    };
    let extent = if image.format == BinaryFormat::Le {
        ("Bytes on last page", hex("LastPageSize"))
    } else {
        ("Page offset shift", hex("PageOffsetShift"))
    };
    let rows = [
        [
            ("Object table count", decimal("ObjectCount")),
            ("Page count", decimal("PhysicalPageCount")),
        ],
        [
            ("Starting EIP", pair("EntryObject", "EntryOffset", ':')),
            ("Page size", hex("PageSize")),
        ],
        [
            ("Starting ESP", pair("StackObject", "StackOffset", ':')),
            extent,
        ],
        [
            ("Fixup section size", hex("FixupSize")),
            ("Loader section size", hex("LoaderSize")),
        ],
        [
            ("Object table", table("ObjectTable")),
            ("Object page", table("PageMap")),
        ],
        [
            ("Object iterat", table("IteratedPages")),
            ("Resident Names", table("ResidentNames")),
        ],
        [
            ("Resource table", table("ResourceTable")),
            ("Count of resources", decimal("ResourceCount")),
        ],
        [
            ("Directives", table("ModuleDirectives")),
            ("Number of directive", decimal("ModuleDirectiveCount")),
        ],
        [
            ("Fixup page", table("FixupPageTable")),
            ("Fixup records", table("FixupRecordTable")),
        ],
        [
            ("Import module", table("ImportModules")),
            ("Number of module", decimal("ImportModuleCount")),
        ],
        [
            ("Import proc", table("ImportProcedures")),
            ("Entry table", table("EntryTable")),
        ],
        [
            ("Data pages offset", hex("DataPages")),
            ("Number preload pages", decimal("PreloadCount")),
        ],
        [
            ("Non-resident Names", hex("NonresidentNames")),
            ("Size of non-res.name", decimal("NonresidentNameSize")),
        ],
        [
            ("Instance in preload", hex("InstancePreload")),
            ("Instance in demand", hex("InstanceDemand")),
        ],
        [
            ("Auto data", hex("AutoDataObject")),
            ("Heap/Stack", pair("HeapSize", "StackSize", '/')),
        ],
        [
            ("Debug info", table("DebugOffset")),
            ("Debug length", hex("DebugSize")),
        ],
    ];
    if body.width >= 70 {
        for (row, [(left, lhs), (right, rhs)]) in
            rows.into_iter().take(usize::from(body.height)).enumerate()
        {
            let y = body.y + row as u16;
            column(frame, Rect::new(body.x + 1, y, 32, 1), left, &lhs);
            frame.render_widget(
                Paragraph::new("│").style(PANEL),
                Rect::new(body.x + 34, y, 1, 1),
            );
            column(frame, Rect::new(body.x + 36, y, 33, 1), right, &rhs);
        }
    } else {
        for (row, (label, value)) in rows
            .into_iter()
            .flatten()
            .take(usize::from(body.height))
            .enumerate()
        {
            column(
                frame,
                Rect::new(body.x, body.y + row as u16, body.width, 1),
                label,
                &value,
            );
        }
    }
    if let Some(selected) = selected {
        render_objects(frame, area, body, image, selected, cursor);
    }
}

fn column(frame: &mut Frame<'_>, area: Rect, label: &str, value: &str) {
    let value_width = (value.len() as u16).min(area.width);
    let label_width = area.width.saturating_sub(value_width + 1);
    frame.render_widget(
        Paragraph::new(label).style(PANEL),
        Rect::new(area.x, area.y, label_width, 1),
    );
    frame.render_widget(
        Paragraph::new(value).right_aligned().style(PANEL),
        Rect::new(area.right() - value_width, area.y, value_width, 1),
    );
}

fn render_objects(
    frame: &mut Frame<'_>,
    area: Rect,
    summary: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    let le = image.format == BinaryFormat::Le;
    let width = if le { 76 } else { 72 };
    let first_width = if le { 12 } else { 7 };
    let title = if le {
        "═Name  Number     Index     Pages   Size     Base   vfBaGT.ZipsdOewr "
    } else {
        "═ Number     Index     Pages   Size     Base   vfBaGT.ZipsdOewr "
    };
    let x = popup(area, width, 0).x;
    let outer = Rect::new(
        x,
        summary.y.saturating_add(2),
        width.min(area.width),
        summary.height,
    );
    let body = nested_table_surface(
        frame,
        area,
        outer,
        Line::from(title),
        if current_object(image, cursor).is_some() {
            Line::default()
        } else {
            Line::from("═ Offset out ")
        },
    );
    let visible = usize::from(body.height);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    let rows = image
        .linear_objects()
        .iter()
        .enumerate()
        .skip(start)
        .take(visible);
    for (index, object) in rows {
        let flags: String = (0..16)
            .rev()
            .map(|bit| {
                if object.flags & (1 << bit) != 0 {
                    'x'
                } else {
                    '.'
                }
            })
            .collect();
        let text = format!(
            "{:>first_width$}{:>10}{:>10} {:08X} {:08X} {flags}",
            index + 1,
            object.page_index,
            object.pages,
            object.size,
            object.address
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
