//! Native NetWare summary and flags panels, over a checked image or over the
//! tolerant reading of a header that strict parsing refused (UX register
//! HDR-05).

use hiewbie_core::FileOffset;
use hiewbie_core::codepage::pc_glyph;
use hiewbie_core::formats::{BinaryFormat, Executable, FieldState, FileRange, NetWareHeader};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::escaped_text;
use super::header_cells::{Cell, DecoderColumn, HeaderWindow, INVALID, cell};
use super::render::{PANEL, dialog_surface_with_dimmed_shadow, render_marked_header_columns};

/// A value's text, and whether the value fails its check.
type Text = (String, bool);

/// Whether a checked image or a tolerant reading is a NetWare module.
pub(super) fn is_netware(image: &Executable) -> bool {
    image.netware.is_some()
        || image.inspection.is_some()
            && matches!(
                image.format,
                BinaryFormat::Nlm | BinaryFormat::Lan | BinaryFormat::Dsk
            )
}

fn value(image: &Executable, name: &str) -> Option<Cell> {
    cell(image, &format!("NetWare.{name}"))
}

fn valid(image: &Executable, name: &str) -> Option<u64> {
    value(image, name).and_then(|cell| cell.value())
}

fn hex(image: &Executable, name: &str) -> Text {
    value(image, name).map_or_else(
        || ("????????".to_owned(), false),
        |cell| (cell.hex(8), cell.is_invalid()),
    )
}

/// A decimal value. Missing bytes keep their hex digits and `??`.
fn decimal(image: &Executable, name: &str, width: usize) -> Text {
    match value(image, name) {
        Some(Cell::Value(value)) => (format!("{value:>width$}"), false),
        Some(Cell::Invalid(value)) => (format!("{value:>width$}"), true),
        Some(Cell::Missing(text)) => (format!("{text:>width$}"), false),
        None => (format!("{:>width$}", "????????"), false),
    }
}

/// The checked payload, or the stored payload whose offset and size pass
/// their checks.
fn payload(image: &Executable, module: Option<&NetWareHeader>, name: &str) -> Option<FileRange> {
    if let Some(module) = module {
        return match name {
            "Code" => module.code,
            "Data" => module.data,
            _ => module.custom,
        };
    }
    let offset = valid(image, &format!("{name}Offset"))?;
    let len = valid(image, &format!("{name}Size")).filter(|len| *len != 0)?;
    Some(FileRange {
        offset: FileOffset::new(offset),
        len,
    })
}

/// Why a tolerant reading has no code-relative procedure: the procedures
/// lie in the code image of an unpacked version 4 module, and a packed
/// payload or another version gives no checked target (H21-07).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProcedureProblem {
    VersionNotStored,
    Packed,
    OtherVersion,
}

pub(super) fn procedure_problem(image: &Executable) -> Option<ProcedureProblem> {
    let version = image
        .inspection
        .as_deref()?
        .field("NetWare.Version")
        .and_then(|field| field.value());
    match version {
        Some(4) => None,
        Some(0x84) => Some(ProcedureProblem::Packed),
        Some(_) => Some(ProcedureProblem::OtherVersion),
        None => Some(ProcedureProblem::VersionNotStored),
    }
}

/// The file offset of a code-relative procedure of a tolerant reading.
fn code_target(image: &Executable, name: &str) -> Option<FileOffset> {
    if procedure_problem(image).is_some() {
        return None;
    }
    let code = payload(image, None, "Code")?;
    let relative = valid(image, name).filter(|relative| *relative < code.len)?;
    code.offset.get().checked_add(relative).map(FileOffset::new)
}

/// The file offsets of the start, exit and check-unload procedures.
fn procedures(image: &Executable, module: Option<&NetWareHeader>) -> [Option<FileOffset>; 3] {
    match module {
        Some(module) => [
            image.entry.and_then(|entry| image.va_to_file(entry).ok()),
            module.exit,
            module.unload,
        ],
        None => [
            image
                .inspection
                .as_deref()
                .and_then(|inspection| inspection.entry),
            code_target(image, "ExitCodeOffset"),
            (valid(image, "CheckUnloadCodeOffset") != Some(0))
                .then(|| code_target(image, "CheckUnloadCodeOffset"))
                .flatten(),
        ],
    }
}

/// The file offsets that F4 Unload, F6 Exit, Ctrl+F2 Custom, Ctrl+F9 Code
/// and Ctrl+F10 Data of a tolerant reading reach.
pub(super) fn inspected_targets(image: &Executable) -> [Option<FileOffset>; 5] {
    let [_, exit, unload] = procedures(image, None);
    let start = |name| payload(image, None, name).map(|range| range.offset);
    [unload, exit, start("Custom"), start("Code"), start("Data")]
}

/// A counted text of a tolerant reading: `?` for a byte past the end of
/// the file, `??` when its length is not stored.
fn inspected_text(image: &Executable, name: &str) -> Text {
    let Some(inspection) = image.inspection.as_deref() else {
        return Text::default();
    };
    let length = inspection.field(&format!("NetWare.{name}Length"));
    let text = inspection.field(&format!("NetWare.{name}"));
    let invalid = [length, text]
        .into_iter()
        .flatten()
        .any(|field| matches!(field.state, FieldState::Invalid(_)));
    let (Some(count), Some(text)) = (length.and_then(|field| field.value()), text) else {
        return ("??".to_owned(), invalid);
    };
    let bytes = text.bytes.iter().take(count as usize);
    (shown_text(bytes), invalid)
}

/// The module name of a tolerant reading, by its length when that is
/// legal, or up to its first zero.
fn inspected_name(image: &Executable) -> Text {
    let Some(inspection) = image.inspection.as_deref() else {
        return Text::default();
    };
    let length = inspection.field("NetWare.ModuleNameLength");
    let name = inspection.field("NetWare.ModuleName");
    let invalid = [length, name]
        .into_iter()
        .flatten()
        .any(|field| matches!(field.state, FieldState::Invalid(_)));
    let (Some(count), Some(name)) = (length.and_then(|field| field.value()), name) else {
        return ("??".to_owned(), invalid);
    };
    let count = if (1..=12).contains(&count) {
        count as usize
    } else {
        name.bytes
            .iter()
            .position(|byte| *byte == Some(0))
            .unwrap_or(name.bytes.len())
    };
    (shown_text(name.bytes.iter().take(count)), invalid)
}

fn shown_text<'a>(bytes: impl Iterator<Item = &'a Option<u8>>) -> String {
    let bytes: Vec<u8> = bytes.map(|byte| byte.unwrap_or(b'?')).collect();
    escaped_text(&String::from_utf8_lossy(&bytes))
}

/// The bytes of a product version word as the file stores them, and where
/// they are.
fn version_word(image: &Executable, name: &str) -> Option<(u64, Vec<Option<u8>>)> {
    let name = format!("NetWare.ProductVersion.{name}");
    if let Some(inspection) = image.inspection.as_deref() {
        let field = inspection.field(&name)?;
        return Some((field.range.offset.get(), field.bytes.clone()));
    }
    let field = image.fields.iter().find(|field| field.name == name)?;
    let bytes = field.value.to_le_bytes();
    Some((
        field.range.offset.get(),
        bytes[..4].iter().copied().map(Some).collect(),
    ))
}

/// The major, minor, revision, year and month words that HIEW's summary
/// shows; `None` for a word with a byte past the end of the file.
fn visible_version(image: &Executable) -> Option<[Option<u32>; 5]> {
    // The HIEW summary reads this prefix. The checked header fields expose
    // the complete values to the field browser and CLI.
    const SUMMARY_END: u64 = 0xc2;

    let (start, _) = version_word(image, "Major")?;
    if start > SUMMARY_END {
        return None;
    }
    let mut words = [None; 5];
    for (index, name) in ["Major", "Minor", "Revision", "Year", "Month"]
        .into_iter()
        .enumerate()
    {
        let (at, mut bytes) = version_word(image, name)?;
        let visible = SUMMARY_END.saturating_sub(at).min(4) as usize;
        bytes[visible..].fill(Some(0));
        words[index] = bytes
            .iter()
            .copied()
            .collect::<Option<Vec<u8>>>()
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes);
    }
    Some(words)
}

fn version_line(words: [Option<u32>; 5]) -> String {
    let [major, minor, revision, year, month] = words;
    let major = major.map_or_else(|| "??".to_owned(), |value| format!("{value:>2}"));
    let minor = minor.map_or_else(|| "??".to_owned(), |value| format!("{value:02}"));
    let revision = match revision {
        None => '?',
        Some(0) => '0',
        Some(value) => pc_glyph((value as u8).wrapping_add(b'b')),
    };
    let month = month.map_or_else(|| "??".to_owned(), |value| format!("{value:02}"));
    let year = year.map_or_else(|| "  ??".to_owned(), |value| format!("{value:>4}"));
    // HIEW 8.63 renders zero in the day position. The field browser
    // retains the actual stored day.
    format!(" Version:    {major}.{minor}.{revision} ( 0/{month}/{year})")
}

fn styled(text: String, invalid: bool) -> Line<'static> {
    if invalid {
        Line::styled(text, PANEL.fg(INVALID))
    } else {
        Line::raw(text)
    }
}

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    module: Option<&NetWareHeader>,
    cursor: FileOffset,
    decoder: &str,
) {
    let version = visible_version(image);
    let body = HeaderWindow {
        width: 74,
        rows: 11 + u16::from(version.is_some()),
        title: Line::default(),
        label: "Decoder",
        decoder,
        column: DecoderColumn::End(32),
    }
    .render(frame, area);
    let texts = [
        ("Description", "Description"),
        ("Screen name", "ScreenName"),
        ("Thread name", "ThreadName"),
    ]
    .map(|(label, name)| {
        let (text, invalid) = match module {
            Some(module) => (
                escaped_text(match name {
                    "Description" => &module.description,
                    "ScreenName" => &module.screen_name,
                    _ => &module.thread_name,
                }),
                false,
            ),
            None => inspected_text(image, name),
        };
        styled(format!(" {label}: {text}"), invalid)
    });
    for (row, line) in texts.into_iter().take(usize::from(body.height)).enumerate() {
        frame.render_widget(
            Paragraph::new(line).style(PANEL),
            Rect::new(body.x, body.y + row as u16, body.width, 1),
        );
    }
    if let Some(words) = version
        && body.height > 3
    {
        frame.render_widget(
            Paragraph::new(version_line(words)).style(PANEL),
            Rect::new(body.x, body.y + 3, body.width, 1),
        );
    }
    let size = |offset: &str, count: &str| {
        let (offset, offset_invalid) = hex(image, offset);
        let (count, count_invalid) = decimal(image, count, 9);
        (
            format!("{offset}[{count}]"),
            offset_invalid || count_invalid,
        )
    };
    let payload = |name: &str| {
        let marker = if payload(image, module, name).is_some_and(|range| range.contains(cursor)) {
            "*"
        } else {
            ""
        };
        let (text, invalid) = size(&format!("{name}Offset"), &format!("{name}Size"));
        (format!("{marker}{text}"), invalid)
    };
    let [start, exit, unload] = procedures(image, module);
    let procedure = |name, destination: Option<FileOffset>| {
        let (relative, invalid) = hex(image, name);
        let file = destination.map_or_else(
            || "--------".to_owned(),
            |file| format!("{:08X}", file.get()),
        );
        (format!("{relative}({file})"), invalid)
    };
    let module_type = match value(image, "ModuleType") {
        Some(Cell::Value(0)) => ("Generic NLM".to_owned(), false),
        Some(Cell::Value(1)) => ("LAN driver".to_owned(), false),
        Some(Cell::Value(2)) => ("Disk driver".to_owned(), false),
        _ => hex(image, "ModuleType"),
    };
    let name = match module {
        Some(module) => (escaped_text(&module.module_name), false),
        None => inspected_name(image),
    };
    let row = |label, (text, invalid): Text| (label, text, invalid);
    let rows = [
        [
            row("Name", name),
            row("Module version", hex(image, "Version")),
        ],
        [
            row("Type", module_type),
            row("Unload", procedure("CheckUnloadCodeOffset", unload)),
        ],
        [
            row("Start", procedure("EntryCodeOffset", start)),
            row("Exit", procedure("ExitCodeOffset", exit)),
        ],
        [
            row("Stack allocation", decimal(image, "StackSize", 0)),
            row(
                "Size of uninit data",
                decimal(image, "UninitializedDataSize", 0),
            ),
        ],
        [row("Code", payload("Code")), row("Data", payload("Data"))],
        [
            row("Custom", payload("Custom")),
            row("Autoload", size("DependencyOffset", "DependencyCount")),
        ],
        [
            row("Fixup", size("FixupOffset", "FixupCount")),
            row("Public", size("DebugOffset", "DebugCount")),
        ],
        [
            row(
                "Import",
                size("ExternalReferenceOffset", "ExternalReferenceCount"),
            ),
            row("Export", size("PublicOffset", "PublicCount")),
        ],
    ];
    let header = (3 + u16::from(version.is_some())).min(body.height);
    render_marked_header_columns(
        frame,
        Rect::new(body.x, body.y + header, body.width, body.height - header),
        rows,
        31,
        32,
    );
}

pub(super) fn render_flags(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    let body = dialog_surface_with_dimmed_shadow(frame, area, 32, 10, "", PANEL);
    let (text, invalid) = hex(image, "Flags");
    let flags = match value(image, "Flags") {
        Some(Cell::Value(flags) | Cell::Invalid(flags)) => Some(flags),
        _ => None,
    };
    let lines = std::iter::once(styled(format!("  Module flags: {text}"), invalid))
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
                let flag = match flags {
                    None => "??",
                    Some(flags) if flags & (1 << bit) == 0 => "No",
                    Some(_) => "Yes",
                };
                Line::raw(format!(" {bit}: {label:<16} :{flag}"))
            }),
        )
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines).style(PANEL), body);
}
