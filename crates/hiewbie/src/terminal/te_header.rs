//! HIEW 8.63's TE header window and ObjTbl over checked TE metadata (#957),
//! or over the tolerant reading of a TE that strict parsing refused (UX
//! register HDR-05).
//!
//! `docs/evidence/hiew-8.63-windows-te-header.json` records the cells that
//! HIEW drew for the generated TE corpus at 80×25 and 100×35.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{BinaryFormat, Executable, FieldState};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::pe_header;
use super::render::{FOCUSED_ROW, HEADER, PANEL, dialog_surface_with_dimmed_shadow};

/// The TE header window is a 49-column frame inside a 53-column panel.
const HEADER_WIDTH: u16 = 53;
/// The labels take 26 columns and the values end in frame column 46. HIEW
/// sets the two directory values one column further right.
const LABEL_WIDTH: usize = 26;
const DIRECTORY_LABEL_WIDTH: usize = 27;
const VALUE_WIDTH: usize = 18;
/// The fixed TE header that the section table follows.
const TE_HEADER_SIZE: u64 = 40;
const SECTION_HEADER_SIZE: u64 = 40;
/// The color of a stored value that fails its check (UX register HDR-05).
const INVALID: Color = Color::Red;

pub(super) fn is_te(image: &Executable) -> bool {
    matches!(
        image.format,
        BinaryFormat::Te32 | BinaryFormat::Te64 | BinaryFormat::TeUnknown
    )
}

fn field(image: &Executable, name: &str) -> Option<u64> {
    image
        .fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.value)
}

/// What one TE value shows: a checked value, a stored value that fails its
/// check, or hex digits with `??` for the bytes past the end of the file
/// (UX register HDR-05).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Cell {
    Value(u64),
    Invalid(u64),
    Missing(String),
}

impl Default for Cell {
    fn default() -> Self {
        Self::Value(0)
    }
}

impl Cell {
    /// The value when it is stored and valid.
    pub(super) fn value(&self) -> Option<u64> {
        match self {
            Self::Value(value) => Some(*value),
            Self::Invalid(_) | Self::Missing(_) => None,
        }
    }

    pub(super) fn is_invalid(&self) -> bool {
        matches!(self, Self::Invalid(_))
    }

    /// Hex digits, at least `width` of them; missing bytes show as `??`.
    fn hex(&self, width: usize) -> String {
        match self {
            Self::Value(value) | Self::Invalid(value) => format!("{value:0width$X}"),
            Self::Missing(text) => format!("{text:0>width$}"),
        }
    }
}

/// A TE value from the checked image, or from the tolerant reading of a
/// header that strict parsing refused.
fn cell(image: &Executable, name: &str) -> Option<Cell> {
    let Some(inspection) = &image.inspection else {
        return field(image, name).map(Cell::Value);
    };
    let field = inspection.field(name)?;
    Some(match (&field.state, field.value()) {
        (FieldState::Available, Some(value)) => Cell::Value(value),
        (FieldState::Invalid(_), Some(value)) => Cell::Invalid(value),
        _ => Cell::Missing(field.hex()),
    })
}

/// One ObjTbl row: a section header and the region it maps.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct TeSection {
    pub(super) name: String,
    pub(super) virtual_size: Cell,
    pub(super) rva: Cell,
    pub(super) raw_size: Cell,
    pub(super) pointer: Cell,
    pub(super) flags: Cell,
    pub(super) region: Option<usize>,
}

/// The section headers in table order. The parser keeps every header as
/// fields and maps each one to a region, so one pass over each list is
/// enough. A tolerant reading lists each declared header, stored or not,
/// and maps none.
pub(super) fn sections(image: &Executable) -> Vec<TeSection> {
    let count = cell(image, "TE.NumberOfSections")
        .and_then(|count| count.value())
        .map_or(0, |count| count.min(u64::from(u8::MAX)));
    if let Some(inspection) = &image.inspection {
        return (0..count)
            .map(|index| {
                let value = |label: &str| {
                    cell(image, &format!("Section[{index}].{label}")).unwrap_or_default()
                };
                let name = inspection
                    .field(&format!("Section[{index}].Name"))
                    .map(|name| {
                        name.bytes
                            .iter()
                            .take_while(|byte| **byte != Some(0))
                            .map(|byte| byte.map_or('?', char::from))
                            .collect()
                    })
                    .unwrap_or_default();
                TeSection {
                    name,
                    virtual_size: value("VirtualSize"),
                    rva: value("VirtualAddress"),
                    raw_size: value("SizeOfRawData"),
                    pointer: value("PointerToRawData"),
                    flags: value("Characteristics"),
                    region: None,
                }
            })
            .collect();
    }
    let mut rows = vec![TeSection::default(); count as usize];
    for field in &image.fields {
        let Some((index, label)) = field
            .name
            .strip_prefix("Section[")
            .and_then(|rest| rest.split_once("]."))
        else {
            continue;
        };
        let Some(row) = index
            .parse::<usize>()
            .ok()
            .and_then(|index| rows.get_mut(index))
        else {
            continue;
        };
        let value = Cell::Value(field.value);
        match label {
            "VirtualSize" => row.virtual_size = value,
            "VirtualAddress" => row.rva = value,
            "SizeOfRawData" => row.raw_size = value,
            "PointerToRawData" => row.pointer = value,
            "Characteristics" => row.flags = value,
            _ => {}
        }
    }
    for (index, region) in image.regions.iter().enumerate() {
        let Some(offset) = region.header.offset.get().checked_sub(TE_HEADER_SIZE) else {
            continue;
        };
        if offset % SECTION_HEADER_SIZE != 0 || region.header.len != SECTION_HEADER_SIZE {
            continue;
        }
        if let Some(row) = usize::try_from(offset / SECTION_HEADER_SIZE)
            .ok()
            .and_then(|row| rows.get_mut(row))
        {
            row.name.clone_from(&region.name);
            row.region = Some(index);
        }
    }
    rows
}

/// Whether ObjTbl has a section header to list: the checked image has one,
/// or the tolerant reading stores at least one byte of the table.
pub(super) fn has_section_table(image: &Executable) -> bool {
    match &image.inspection {
        None => !sections(image).is_empty(),
        Some(inspection) => inspection.fields.iter().any(|field| {
            field.name.starts_with("Section[") && field.state != FieldState::Unavailable
        }),
    }
}

/// The ObjTbl row whose file bytes contain the cursor.
pub(super) fn current_section(image: &Executable, cursor: FileOffset) -> Option<usize> {
    sections(image).iter().position(|section| {
        section
            .region
            .and_then(|index| image.regions.get(index))
            .is_some_and(|region| region.file.contains(cursor))
    })
}

/// The Offset column: the raw pointer less the bytes that the TE header
/// stripped from the original PE file, in 32 bits as HIEW shows it. Without
/// a valid stripped size the offset is unknown: `??` when its bytes are
/// missing, the pointer in the invalid color when it fails its check.
fn file_offset(image: &Executable, pointer: &Cell) -> Cell {
    let bias = cell(image, "TE.StrippedSize").unwrap_or_default();
    let offset = |pointer: u64, bias: u64| {
        u64::from((pointer as u32).wrapping_sub(bias.saturating_sub(TE_HEADER_SIZE) as u32))
    };
    match (pointer, bias) {
        (Cell::Value(pointer), Cell::Value(bias)) => Cell::Value(offset(*pointer, bias)),
        (Cell::Invalid(pointer), Cell::Value(bias)) => Cell::Invalid(offset(*pointer, bias)),
        (Cell::Missing(text), _) => Cell::Missing(text.clone()),
        (Cell::Value(pointer) | Cell::Invalid(pointer), Cell::Invalid(_)) => {
            Cell::Invalid(*pointer)
        }
        (_, Cell::Missing(_)) => Cell::Missing("?".repeat(8)),
    }
}

/// A row of the TE window: its label, its value and whether the value fails
/// its check.
type HeaderRow = (&'static str, String, bool);

fn header_rows(image: &Executable) -> Vec<HeaderRow> {
    let row = |label, name: &str, show: &dyn Fn(u64) -> String, width| -> HeaderRow {
        let shown = cell(image, name);
        let text = match &shown {
            None => String::new(),
            Some(Cell::Value(value) | Cell::Invalid(value)) => show(*value),
            Some(missing) => missing.hex(width),
        };
        (label, text, shown.is_some_and(|shown| shown.is_invalid()))
    };
    let hex = |value: u64| format!("{value:08X}");
    let directory = |label, name: &str| -> HeaderRow {
        let rva = cell(image, &format!("TE.{name}.RVA"));
        let size = cell(image, &format!("TE.{name}.Size"));
        let invalid = [&rva, &size]
            .iter()
            .any(|cell| cell.as_ref().is_some_and(Cell::is_invalid));
        let text = rva.zip(size).map_or_else(String::new, |(rva, size)| {
            format!("{}[{}]", rva.hex(8), size.hex(8))
        });
        (label, text, invalid)
    };
    let split = |base: u64| format!("{:08X}`{:08X}", base >> 32, base & 0xFFFF_FFFF);
    let mut base = row("Image base", "TE.ImageBase", &split, 16);
    if base.1.len() == 16 {
        base.1.insert(8, '`');
    }
    vec![
        row("Machine", "TE.Machine", &pe_header::machine_name, 4),
        row(
            "Count of sections",
            "TE.NumberOfSections",
            &|count| count.to_string(),
            2,
        ),
        row("Subsystem", "TE.Subsystem", &pe_header::subsystem_name, 2),
        row("Stripped size", "TE.StrippedSize", &hex, 8),
        row("Entry point", "TE.AddressOfEntryPoint", &hex, 8),
        row("Base of code", "TE.BaseOfCode", &hex, 8),
        base,
        directory("Base relocation directory", "BaseRelocation"),
        directory("Debug directory", "Debug"),
    ]
}

/// HIEW 8.63's TE header window, in the same dimmed-shadow surface as the PE
/// summary.
pub(super) fn render_header(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    let rows = header_rows(image);
    let height = u16::try_from(rows.len())
        .unwrap_or(u16::MAX)
        .saturating_add(4);
    let body = dialog_surface_with_dimmed_shadow(frame, area, HEADER_WIDTH, height, "", PANEL);
    for ((label, value, invalid), y) in rows.into_iter().zip(body.y..body.bottom()) {
        let width = if label.ends_with("directory") {
            DIRECTORY_LABEL_WIDTH
        } else {
            LABEL_WIDTH
        };
        let value_style = if invalid { PANEL.fg(INVALID) } else { PANEL };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw(format!(" {label:<width$}")),
                Span::styled(format!("{value:>VALUE_WIDTH$}"), value_style),
            ]))
            .style(PANEL),
            Rect::new(body.x, y, body.width, 1),
        );
    }
}

/// HIEW 8.63's TE ObjTbl: the PE section table frame with the section
/// headers and their raw pointers less the stripped bytes.
pub(super) fn render_sections(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    let offset_out = current_section(image, cursor).is_none();
    let body = pe_header::object_table(frame, area, offset_out);
    if body.is_empty() {
        return;
    }
    let visible = usize::from(body.height);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    for (row, (index, section)) in sections(image)
        .into_iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .enumerate()
    {
        let style = if index == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        let name = super::escaped_text(&section.name);
        let offset = file_offset(image, &section.pointer);
        let mut spans = vec![Span::raw(format!("{:>5} {name:<8.8}", index + 1))];
        for value in [
            &section.virtual_size,
            &section.rva,
            &section.raw_size,
            &offset,
            &section.flags,
        ] {
            spans.push(Span::raw(" "));
            let text = value.hex(8);
            spans.push(if value.is_invalid() {
                Span::styled(text, style.fg(INVALID))
            } else {
                Span::raw(text)
            });
        }
        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(style),
            Rect::new(body.x, body.y + row as u16, body.width, 1),
        );
    }
}
