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
    render_header_columns, render_header_columns_with_widths,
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
    let fields = |name| field(image, name);
    let hex = |name| format!("{:08X}", fields(name));
    let decimal = |name| fields(name).to_string();
    let pair =
        |left, right, separator| format!("{:08X}{separator}{:08X}", fields(left), fields(right));
    let table = |name| table_offset(image, name);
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
    render_header_columns(frame, body, rows);
    if let Some(selected) = selected {
        render_objects(frame, area, body, image, selected, cursor);
    }
}

fn field(image: &Executable, name: &str) -> u64 {
    let prefix = match image.format {
        BinaryFormat::Le => "LE.",
        _ => "LX.",
    };
    image
        .fields
        .iter()
        .find(|field| field.name.strip_prefix(prefix) == Some(name))
        .map_or(0, |field| field.value)
}

fn table_offset(image: &Executable, name: &str) -> String {
    let relative = field(image, name);
    let header = signature_offset(image).map_or(0, FileOffset::get);
    let absolute = if relative == 0 { 0 } else { header + relative };
    format!("{relative:08X}/{absolute:08X}")
}

pub(super) fn is_virtual_device(image: &Executable) -> bool {
    module_type(field(image, "Flags")) == 5
}

fn module_type(flags: u64) -> u64 {
    (flags >> 15) & 7
}

pub(super) fn render_flags(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, 68, 18, "", PANEL);
    let cpu = field(image, "CPU");
    let os = field(image, "TargetOS");
    let cpu_label = format!("CPU type({cpu:04X})");
    let os_label = format!("OS type({os:04X})");
    let cpu_name = match cpu {
        1 => "80286".into(),
        2 => "80386".into(),
        3 => "80486".into(),
        _ => format!("({cpu})"),
    };
    let os_name = match os {
        1 => "OS/2".into(),
        2 => "Windows".into(),
        3 => "MS-DOS 4.x".into(),
        4 => "Windows386".into(),
        _ => format!("({os})"),
    };
    let ordering = |name| match field(image, name) {
        0 => "Little endian".into(),
        1 => "Big endian".into(),
        value => format!("({value})"),
    };
    let hex = |name| format!("{:08X}", field(image, name));
    let columns = [
        [(&*cpu_label, cpu_name), (&*os_label, os_name)],
        [
            ("Byte ordering", ordering("ByteOrder")),
            ("Format level", hex("Level")),
        ],
        [
            ("Word ordering", ordering("WordOrder")),
            ("Module version", hex("Version")),
        ],
        [
            ("PerPageSum", table_offset(image, "PageChecksums")),
            ("NonRes checksum", hex("NonresidentNameChecksum")),
        ],
        [
            ("Fixup checksum", hex("FixupChecksum")),
            ("Loader checksum", hex("LoaderChecksum")),
        ],
        [("Module flags", hex("Flags")), ("", String::new())],
    ];
    let column_rows = if body.width >= 62 { 6 } else { 12 };
    let column_area = Rect::new(body.x, body.y, body.width, body.height.min(column_rows));
    render_header_columns_with_widths(frame, column_area, columns, 30, 27);

    let flags = field(image, "Flags");
    let bit = |index: u8| (flags >> index) & 1 == 1;
    let yes_no = |value| if value { "Yes" } else { "No" };
    let application = (flags >> 8) & 3;
    let application_label = format!("{:<21}({application})", "Application type");
    let application_name = match application {
        1 => "Full screen",
        2 => "Compatible with P.M. API",
        3 => "Uses P.M. API",
        _ => "(0)",
    };
    let module = module_type(flags);
    let module_label = format!("{:<21}({module})", "Module type");
    let module_name = match module {
        0 => "EXE".into(),
        1 => "DLL".into(),
        4 => "Phys.dev.driver".into(),
        5 => "Virt.dev.driver".into(),
        6 => "Pr.phys.dev.driver".into(),
        _ => format!("({module})"),
    };
    // These display flags describe whether the fixups remain to be applied.
    let rows = [
        ("2", "Per-process library init", yes_no(bit(2))),
        ("3", "System DLL", yes_no(bit(3))),
        ("4", "Internal fixups", yes_no(!bit(4))),
        ("5", "External fixups", yes_no(!bit(5))),
        ("8-9", &application_label, application_name),
        ("13", "Error in module", yes_no(bit(13))),
        ("15-17", &module_label, &module_name),
        ("30", "Per-process library term", yes_no(bit(30))),
    ];
    let lines: Vec<_> = rows
        .into_iter()
        .map(|(bits, label, value)| Line::raw(format!(" {bits:>5}: {label:<24}: {value}")))
        .collect();
    frame.render_widget(
        Paragraph::new(lines).style(PANEL),
        Rect::new(
            body.x,
            column_area.bottom(),
            body.width,
            body.height.saturating_sub(column_area.height),
        ),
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
