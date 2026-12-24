//! LE/LX summary and nested object table over checked executable metadata,
//! or over the tolerant reading of a header that strict parsing refused (UX
//! register HDR-05).

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{BinaryFormat, Executable};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::header_cells::{Cell, DecoderColumn, HeaderWindow, cell};
use super::portable_header::{MarkedRow, Marker, inspected_count, marked_line};
use super::render::{
    FOCUSED_ROW, HEADER, PANEL, dialog_surface_with_dimmed_shadow, nested_table_surface, popup,
    render_marked_header_columns,
};

const WIDTH: u16 = 76;
/// The rows of the header.
const ROWS: u16 = 16;

pub(super) fn is_linear(image: &Executable) -> bool {
    matches!(image.format, BinaryFormat::Le | BinaryFormat::Lx)
}

/// The name of the header field `name`: `LE.name` or `LX.name`.
fn header_name(image: &Executable, name: &str) -> String {
    format!("{}.{name}", image.format)
}

pub(super) fn signature_offset(image: &Executable) -> Option<FileOffset> {
    if !is_linear(image) {
        return None;
    }
    let name = header_name(image, "Signature");
    match &image.inspection {
        Some(inspection) => inspection.field(&name).map(|field| field.range.offset),
        None => image
            .fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.range.offset),
    }
}

pub(super) fn current_object(image: &Executable, cursor: FileOffset) -> Option<usize> {
    let address = image.file_to_va(cursor).ok()?.get();
    image
        .linear_objects()
        .iter()
        .position(|object| address >= object.address && address - object.address < object.size)
}

/// One value of the LE/LX windows: its text, and whether a stored value that
/// it shows fails its check.
type Value = (String, bool);

/// The text of the header field `name`: `text` of a stored value, or its hex
/// digits with `??` for missing bytes.
fn value(image: &Executable, name: &str, width: usize, text: impl Fn(u64) -> String) -> Value {
    match cell(image, &header_name(image, name)) {
        Some(Cell::Value(value)) => (text(value), false),
        Some(Cell::Invalid(value)) => (text(value), true),
        Some(missing @ Cell::Missing(_)) => (missing.hex(width), false),
        None => ("?".repeat(width), false),
    }
}

fn hex(image: &Executable, name: &str) -> Value {
    value(image, name, 8, |value| format!("{value:08X}"))
}

fn decimal(image: &Executable, name: &str) -> Value {
    value(image, name, 8, |value| value.to_string())
}

fn joined((left, left_bad): Value, separator: char, (right, right_bad): Value) -> Value {
    (format!("{left}{separator}{right}"), left_bad || right_bad)
}

/// A table offset relative to the header, and the file offset it names.
fn table(image: &Executable, name: &str) -> Value {
    let relative = hex(image, name);
    let absolute = match cell(image, &header_name(image, name)) {
        Some(Cell::Value(0) | Cell::Invalid(0)) => "00000000".to_owned(),
        Some(Cell::Value(relative) | Cell::Invalid(relative)) => signature_offset(image)
            .and_then(|header| header.get().checked_add(relative))
            .map_or_else(
                || "????????".to_owned(),
                |absolute| format!("{absolute:08X}"),
            ),
        _ => "????????".to_owned(),
    };
    joined(relative, '/', (absolute, false))
}

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: Option<usize>,
    cursor: FileOffset,
    decoder: &str,
) {
    let body = HeaderWindow {
        width: WIDTH,
        rows: ROWS,
        title: Line::default(),
        label: "Decoder",
        decoder,
        column: DecoderColumn::End(33),
    }
    .render(frame, area);
    let hex = |name| hex(image, name);
    let decimal = |name| decimal(image, name);
    let pair = |left, right, separator| joined(hex(left), separator, hex(right));
    let table = |name| table(image, name);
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
    let rows = rows.map(|row| row.map(|(label, (value, invalid))| (label, value, invalid)));
    render_marked_header_columns(frame, body, rows, 32, 33);
    if let Some(selected) = selected {
        render_objects(frame, area, body, image, selected, cursor);
    }
}

pub(super) fn render_flags(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, 68, 18, "", PANEL);
    let cpu = cell(image, &header_name(image, "CPU"));
    let os = cell(image, &header_name(image, "TargetOS"));
    let code = |cell: &Option<Cell>| {
        cell.as_ref()
            .map_or_else(|| "????".to_owned(), |cell| cell.hex(4))
    };
    let cpu_label = format!("CPU type({})", code(&cpu));
    let os_label = format!("OS type({})", code(&os));
    let cpu_name = match cpu.and_then(|cpu| cpu.value()) {
        Some(1) => "80286".into(),
        Some(2) => "80386".into(),
        Some(3) => "80486".into(),
        Some(cpu) => format!("({cpu})"),
        None => String::new(),
    };
    let os_name = match os.and_then(|os| os.value()) {
        Some(1) => "OS/2".into(),
        Some(2) => "Windows".into(),
        Some(3) => "MS-DOS 4.x".into(),
        Some(4) => "Windows386".into(),
        Some(os) => format!("({os})"),
        None => String::new(),
    };
    let ordering = |name| {
        value(image, name, 2, |value| match value {
            0 => "Little endian".into(),
            1 => "Big endian".into(),
            value => format!("({value})"),
        })
    };
    let hex = |name| hex(image, name);
    let columns = [
        [
            (&*cpu_label, (cpu_name, false)),
            (&*os_label, (os_name, false)),
        ],
        [
            ("Byte ordering", ordering("ByteOrder")),
            ("Format level", hex("Level")),
        ],
        [
            ("Word ordering", ordering("WordOrder")),
            ("Module version", hex("Version")),
        ],
        [
            ("PerPageSum", table(image, "PageChecksums")),
            ("NonRes checksum", hex("NonresidentNameChecksum")),
        ],
        [
            ("Fixup checksum", hex("FixupChecksum")),
            ("Loader checksum", hex("LoaderChecksum")),
        ],
        [("Module flags", hex("Flags")), ("", (String::new(), false))],
    ];
    let columns = columns.map(|row| row.map(|(label, (value, invalid))| (label, value, invalid)));
    let column_rows = if body.width >= 62 { 6 } else { 12 };
    let column_area = Rect::new(body.x, body.y, body.width, body.height.min(column_rows));
    render_marked_header_columns(frame, column_area, columns, 30, 27);

    // F2 opens this page over a tolerant reading only when the flags are
    // stored and valid (HDR-05).
    let flags = cell(image, &header_name(image, "Flags"))
        .and_then(|flags| flags.value())
        .unwrap_or(0);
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
    let module = (flags >> 15) & 7;
    let module_label = format!("{:<21}({module})", "Module type");
    let module_name = match module {
        0 => "EXE".into(),
        1 => "DLL".into(),
        4 => "Phys.dev.driver".into(),
        5 => "Virt.dev.driver".into(),
        6 => "Pr.phys.dev.driver".into(),
        7 => "Pr.virt.dev.driver".into(),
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
    let rows = object_rows(image, first_width);
    for (index, row) in rows.iter().enumerate().skip(start).take(visible) {
        let y = body.y + (index - start) as u16;
        if index == selected {
            frame.render_widget(
                Paragraph::new(marked_line(&row.text, &row.invalid)).style(FOCUSED_ROW),
                Rect::new(body.x.saturating_add(1), y, body.width.saturating_sub(2), 1),
            );
        } else {
            // The leading spaces keep the surface's color.
            let trimmed = row.text.len() - row.text.trim_start().len();
            let marks: Vec<_> = row
                .invalid
                .iter()
                .map(|mark| mark.start.saturating_sub(trimmed)..mark.end.saturating_sub(trimmed))
                .collect();
            let prefix = (trimmed + 1) as u16;
            frame.render_widget(
                Paragraph::new(marked_line(&row.text[trimmed..], &marks))
                    .style(HEADER.fg(Color::Blue)),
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

fn flag_bits(flags: Option<u64>) -> String {
    flags.map_or_else(
        || "?".repeat(16),
        |flags| {
            (0..16)
                .rev()
                .map(|bit| if flags & (1 << bit) != 0 { 'x' } else { '.' })
                .collect()
        },
    )
}

/// The rows of the object table and the columns of values that fail their
/// checks.
fn object_rows(image: &Executable, first_width: usize) -> Vec<MarkedRow> {
    if image.inspection.is_none() {
        return image
            .linear_objects()
            .iter()
            .enumerate()
            .map(|(index, object)| {
                MarkedRow::from(format!(
                    "{:>first_width$}{:>10}{:>10} {:08X} {:08X} {}",
                    index + 1,
                    object.page_index,
                    object.pages,
                    object.size,
                    object.address,
                    flag_bits(Some(object.flags)),
                ))
            })
            .collect();
    }
    (0..inspected_count(image, "Object"))
        .map(|index| inspected_object_row(image, index, first_width))
        .collect()
}

/// An object row of a tolerant reading (UX register HDR-05): missing bytes
/// show as `?` and values that fail their checks in red.
fn inspected_object_row(image: &Executable, index: usize, first_width: usize) -> MarkedRow {
    let name = |label: &str| format!("Object[{index}].{label}");
    let text = |label: &str, decimal: bool| match cell(image, &name(label)) {
        Some(Cell::Value(value) | Cell::Invalid(value)) if decimal => value.to_string(),
        Some(cell) => cell.hex(8),
        None => "?".repeat(8),
    };
    let pad = |label: &str| " ".repeat(10usize.saturating_sub(text(label, true).chars().count()));
    Marker::new(image, name(""))
        .text(&format!("{:>first_width$}", index + 1))
        .text(&pad("PageIndex"))
        .value("PageIndex", &text("PageIndex", true))
        .text(&pad("PageCount"))
        .value("PageCount", &text("PageCount", true))
        .text(" ")
        .value("VirtualSize", &text("VirtualSize", false))
        .text(" ")
        .value("RelocationBase", &text("RelocationBase", false))
        .text(" ")
        .text(&flag_bits(
            cell(image, &name("Flags")).and_then(|flags| flags.value()),
        ))
        .done()
}
