//! NE summary and segment table over validated loader metadata.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{Executable, NeAddress, NeSelfLoader};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::header_cells::{Cell, DecoderColumn, HeaderWindow, cell};
use super::portable_header::{MarkedRow, Marker, inspected_count, marked_line};
use super::render::{
    FOCUSED_ROW, HEADER, PANEL, dialog_surface_with_dimmed_shadow, nested_table_surface, popup,
    render_legacy_name_list, render_marked_header_columns,
};

/// The flag bit of a data segment.
const SEGMENT_DATA: u16 = 0x0001;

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

/// Where the NE header starts: from the checked image, or from the DOS stub
/// of a tolerant reading (UX register HDR-05).
pub(super) fn header_offset(image: &Executable) -> Option<FileOffset> {
    image.ne.map(|ne| ne.header.offset).or_else(|| {
        image
            .inspection
            .as_ref()
            .and(image.dos_stub)
            .map(|stub| stub.newer_header)
    })
}

/// One value of the NE window: its text, and whether a stored value that it
/// shows fails its check.
type Value = (String, bool);

/// The text of the NE header field `name`: `text` of a stored value, its hex
/// digits with `??` for missing bytes, or `absent` when the header is too
/// short to hold the field.
fn value(image: &Executable, name: &str, width: usize, text: impl Fn(u64) -> String) -> Value {
    optional_value(image, name, width, text).unwrap_or_default()
}

fn optional_value(
    image: &Executable,
    name: &str,
    width: usize,
    text: impl Fn(u64) -> String,
) -> Option<Value> {
    Some(match cell(image, &format!("NE.{name}"))? {
        Cell::Value(value) => (text(value), false),
        Cell::Invalid(value) => (text(value), true),
        missing @ Cell::Missing(_) => (missing.hex(width), false),
    })
}

fn decimal(image: &Executable, name: &str, width: usize) -> Value {
    value(image, name, width, |value| value.to_string())
}

fn hex(image: &Executable, name: &str, width: usize) -> Value {
    value(image, name, width, |value| format!("{value:0width$X}"))
}

fn joined((left, left_bad): Value, separator: &str, (right, right_bad): Value) -> Value {
    (format!("{left}{separator}{right}"), left_bad || right_bad)
}

/// A table offset relative to the header, and the file offset it names.
fn table(image: &Executable, name: &str, header: Option<FileOffset>) -> Value {
    let relative = hex(image, name, 4);
    let absolute = match cell(image, &format!("NE.{name}")) {
        Some(Cell::Value(0) | Cell::Invalid(0)) => "00000000".to_owned(),
        Some(Cell::Value(relative) | Cell::Invalid(relative)) => header
            .and_then(|header| header.get().checked_add(relative))
            .map_or_else(
                || "????????".to_owned(),
                |absolute| format!("{absolute:08X}"),
            ),
        _ => "????????".to_owned(),
    };
    joined(relative, "/", (absolute, false))
}

fn os_type(image: &Executable) -> Value {
    match cell(image, "NE.TargetOS") {
        None => ("Not recorded".to_owned(), false),
        Some(Cell::Value(os) | Cell::Invalid(os)) => {
            let system = match os {
                1 => "OS/2".to_owned(),
                2 => "Windows".to_owned(),
                3 => "DOS4".to_owned(),
                4 => "Win386".to_owned(),
                _ => format!("({os})"),
            };
            (format!("({os:04X}) {system:>10}"), false)
        }
        Some(missing) => (format!("({}) {:>10}", missing.hex(4), ""), false),
    }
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
        width: 76,
        rows: 13,
        title: Line::default(),
        label: "Decoder",
        decoder,
        column: DecoderColumn::End(33),
    }
    .render(frame, area);
    let header = header_offset(image);
    let decimal = |name| decimal(image, name, 4);
    let word = |name| hex(image, name, 4);
    let dword = |name| hex(image, name, 8);
    let table = |name| table(image, name, header);
    let dashes = || ("--".to_owned(), false);
    let flags = word("Flags");
    let flags = (
        format!(
            "{} {} {}",
            flags.0.get(2..4).unwrap_or("??"),
            flags.0.get(..2).unwrap_or("??"),
            optional_value(image, "AdditionalFlags", 2, |value| format!("{value:02X}"))
                .unwrap_or_else(dashes)
                .0,
        ),
        flags.1,
    );
    let alignment = optional_value(image, "SectorShift", 4, |shift| shift.to_string())
        .unwrap_or_else(|| ("9 def.".to_owned(), false));
    let linker = joined(
        decimal("LinkerMajor"),
        ".",
        value(image, "LinkerMinor", 2, |minor| format!("{minor:02}")),
    );
    let rows = [
        [
            ("Count of file segments", decimal("SegmentCount")),
            ("OS type", os_type(image)),
        ],
        [
            ("Segment alignment shift", alignment),
            ("Linker version", linker),
        ],
        [
            (
                "CS:IP setting",
                joined(word("InitialCS"), ":", word("InitialIP")),
            ),
            ("Checksum", dword("Checksum")),
        ],
        [
            (
                "SS:SP setting",
                joined(word("InitialSS"), ":", word("InitialSP")),
            ),
            ("Flags (Prog Appl Other)", flags),
        ],
        [
            ("Heap allocation", word("InitialHeap")),
            ("Automatic data seg.number", decimal("AutomaticDataSegment")),
        ],
        [
            ("Stack allocation", word("InitialStackSize")),
            (
                "Count of moveable entries",
                optional_value(image, "MovableEntryCount", 4, |count| count.to_string())
                    .unwrap_or_else(dashes),
            ),
        ],
        [
            ("Segment table", table("SegmentTableOffset")),
            ("", (String::new(), false)),
        ],
        [
            ("Resource table", table("ResourceTableOffset")),
            (
                "Count of resources",
                optional_value(image, "ResourceCount", 4, |count| count.to_string())
                    .unwrap_or_else(dashes),
            ),
        ],
        [
            ("Resident Names", table("ResidentNameOffset")),
            ("", (String::new(), false)),
        ],
        [
            ("Module Reference", table("ModuleReferenceOffset")),
            ("Entries in Module Reference", decimal("ModuleCount")),
        ],
        [
            ("Imported Names", table("ImportedNameOffset")),
            ("", (String::new(), false)),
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
    let rows = rows.map(|row| row.map(|(label, (value, invalid))| (label, value, invalid)));
    render_marked_header_columns(frame, body, rows, 32, 33);
    if let Some(selected) = selected {
        render_segments(frame, area, body, image, selected, cursor);
    }
}

/// The sector shift that places segment data, when it is valid: a zero or a
/// short header without the word means the default of 9.
fn sector_shift(image: &Executable) -> Result<u64, Cell> {
    match cell(image, "NE.SectorShift") {
        None | Some(Cell::Value(0)) => Ok(9),
        Some(Cell::Value(shift)) => Ok(shift),
        Some(other) => Err(other),
    }
}

/// The rows of the segment table and the columns of values that fail their
/// checks.
fn segment_rows(image: &Executable) -> Vec<MarkedRow> {
    if image.inspection.is_none() {
        return image
            .ne_segments()
            .iter()
            .zip(&image.regions)
            .enumerate()
            .map(|(index, (segment, region))| {
                let offset = region.file.offset.get();
                let end = if segment.sector == 0 {
                    0
                } else {
                    offset.saturating_add(segment.declared_len())
                };
                MarkedRow::from(segment_row(
                    index,
                    if region.executable { "CODE" } else { "DATA" },
                    &format!("{offset:08X}-{end:08X}"),
                    &[
                        format!("{:04X}", segment.sector),
                        format!("{:04X}", segment.image_len),
                        format!("{:04X}", segment.minimum_allocation),
                    ],
                    &flag_bits(Some(u64::from(segment.flags))),
                ))
            })
            .collect();
    }
    let shift = sector_shift(image);
    (0..inspected_count(image, "Segment"))
        .map(|index| inspected_segment_row(image, index, shift.clone()))
        .collect()
}

fn segment_row(index: usize, kind: &str, area: &str, words: &[String; 3], flags: &str) -> String {
    let ordinal = index + 1;
    let [sector, length, allocation] = words;
    format!("{ordinal:>4}/{ordinal:04X} {kind} {area} {sector} {length} {allocation} {flags}")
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

/// A segment row of a tolerant reading (UX register HDR-05). The area in the
/// file needs a valid shift and the stored sector and length; it shows `?`
/// when a byte it needs is missing and `-` in red when a value it needs fails
/// its check.
fn inspected_segment_row(image: &Executable, index: usize, shift: Result<u64, Cell>) -> MarkedRow {
    let name = |label: &str| format!("Segment[{index}].{label}");
    let stored = |label: &str| match cell(image, &name(label)) {
        Some(Cell::Value(value) | Cell::Invalid(value)) => Ok(value),
        Some(cell) => Err(cell),
        None => Err(Cell::Missing(String::new())),
    };
    let word = |label: &str| match cell(image, &name(label)) {
        Some(cell) => cell.hex(4),
        None => "????".to_owned(),
    };
    let flags = stored("Flags").ok();
    let kind = flags.map_or("????", |flags| {
        if flags & u64::from(SEGMENT_DATA) == 0 {
            "CODE"
        } else {
            "DATA"
        }
    });
    let failed = || Err("-".repeat(17));
    let area = match (shift, stored("Sector"), stored("Length")) {
        (_, Ok(0), _) => Ok("00000000-00000000".to_owned()),
        (Ok(shift), Ok(sector), Ok(length)) => u32::try_from(shift)
            .ok()
            .and_then(|shift| 1_u64.checked_shl(shift))
            .and_then(|unit| sector.checked_mul(unit))
            .and_then(|start| Some((start, start.checked_add(segment_len(length))?)))
            .map_or_else(failed, |(start, end)| Ok(format!("{start:08X}-{end:08X}"))),
        (shift, sector, length) => {
            if [shift.err(), sector.err(), length.err()]
                .into_iter()
                .flatten()
                .any(|cell| cell.is_invalid())
            {
                failed()
            } else {
                Ok("????????-????????".to_owned())
            }
        }
    };
    let ordinal = index + 1;
    let row = Marker::new(image, name("")).text(&format!("{ordinal:>4}/{ordinal:04X} {kind} "));
    let row = match area {
        Ok(area) => row.text(&area),
        Err(area) => row.marked(&area),
    };
    row.text(" ")
        .value("Sector", &word("Sector"))
        .text(" ")
        .value("Length", &word("Length"))
        .text(" ")
        .value("MinimumAllocation", &word("MinimumAllocation"))
        .text(" ")
        .text(&flag_bits(flags))
        .done()
}

/// Segment data size: a zero length word means 64 KiB.
fn segment_len(word: u64) -> u64 {
    if word == 0 { 0x10000 } else { word }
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
    let rows = segment_rows(image);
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

fn field(image: &Executable, name: &str) -> u64 {
    cell(image, &format!("NE.{name}"))
        .and_then(|cell| cell.value())
        .unwrap_or(0)
}

pub(super) fn render_flags(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, 61, 21, "", PANEL);
    let flags = field(image, "Flags");
    let program = flags & 0xff;
    let application = flags >> 8;
    let other = cell(image, "NE.AdditionalFlags");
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
    if let Some(Cell::Value(other)) = other {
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
    } else if other.is_some() {
        // A tolerant reading whose byte at 37h is past the end of the file.
        lines.push(Line::raw(" 0037:           Other flags: ??"));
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
