//! HIEW 8.63's TE header window and ObjTbl over checked TE metadata (#957).
//!
//! `docs/evidence/hiew-8.63-windows-te-header.json` records the cells that
//! HIEW drew for the generated TE corpus at 80×25 and 100×35.

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{BinaryFormat, Executable};
use ratatui::Frame;
use ratatui::layout::Rect;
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

/// One ObjTbl row: a stored section header and the region it maps.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct TeSection {
    pub(super) name: String,
    pub(super) virtual_size: u32,
    pub(super) rva: u32,
    pub(super) raw_size: u32,
    pub(super) pointer: u32,
    pub(super) flags: u32,
    pub(super) region: Option<usize>,
}

/// The stored section headers in table order. The parser keeps every header
/// as fields and maps each one to a region, so one pass over each list is
/// enough.
pub(super) fn sections(image: &Executable) -> Vec<TeSection> {
    let count =
        field(image, "TE.NumberOfSections").map_or(0, |count| count.min(u64::from(u8::MAX)));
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
        let value = u32::try_from(field.value).unwrap_or(u32::MAX);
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

/// The ObjTbl row whose file bytes contain the cursor.
pub(super) fn current_section(image: &Executable, cursor: FileOffset) -> Option<usize> {
    sections(image).iter().position(|section| {
        section
            .region
            .and_then(|index| image.regions.get(index))
            .is_some_and(|region| region.file.contains(cursor))
    })
}

/// The bytes that the TE header stripped from the original PE file, which
/// HIEW subtracts from each raw pointer in the Offset column.
fn stripped_bias(image: &Executable) -> u32 {
    field(image, "TE.StrippedSize")
        .and_then(|size| size.checked_sub(TE_HEADER_SIZE))
        .and_then(|bias| u32::try_from(bias).ok())
        .unwrap_or(0)
}

fn header_rows(image: &Executable) -> Vec<(&'static str, String)> {
    let hex = |name| field(image, name).map_or_else(String::new, |value| format!("{value:08X}"));
    let directory = |name: &str| {
        let rva = field(image, &format!("TE.{name}.RVA"));
        let size = field(image, &format!("TE.{name}.Size"));
        rva.zip(size)
            .map_or_else(String::new, |(rva, size)| format!("{rva:08X}[{size:08X}]"))
    };
    vec![
        (
            "Machine",
            field(image, "TE.Machine").map_or_else(String::new, pe_header::machine_name),
        ),
        (
            "Count of sections",
            field(image, "TE.NumberOfSections").map_or_else(String::new, |count| count.to_string()),
        ),
        (
            "Subsystem",
            field(image, "TE.Subsystem").map_or_else(String::new, pe_header::subsystem_name),
        ),
        ("Stripped size", hex("TE.StrippedSize")),
        ("Entry point", hex("TE.AddressOfEntryPoint")),
        ("Base of code", hex("TE.BaseOfCode")),
        (
            "Image base",
            field(image, "TE.ImageBase").map_or_else(String::new, |base| {
                format!("{:08X}`{:08X}", base >> 32, base & 0xFFFF_FFFF)
            }),
        ),
        ("Base relocation directory", directory("BaseRelocation")),
        ("Debug directory", directory("Debug")),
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
    for ((label, value), y) in rows.into_iter().zip(body.y..body.bottom()) {
        let width = if label.ends_with("directory") {
            DIRECTORY_LABEL_WIDTH
        } else {
            LABEL_WIDTH
        };
        frame.render_widget(
            Paragraph::new(format!(" {label:<width$}{value:>VALUE_WIDTH$}")).style(PANEL),
            Rect::new(body.x, y, body.width, 1),
        );
    }
}

/// HIEW 8.63's TE ObjTbl: the PE section table frame with the stored section
/// headers and their raw pointers less the stripped bytes.
pub(super) fn render_sections(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    use ratatui::style::Color;

    let offset_out = current_section(image, cursor).is_none();
    let body = pe_header::object_table(frame, area, offset_out);
    if body.is_empty() {
        return;
    }
    let bias = stripped_bias(image);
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
        let text = format!(
            "{:>5} {name:<8.8} {:08X} {:08X} {:08X} {:08X} {:08X}",
            index + 1,
            section.virtual_size,
            section.rva,
            section.raw_size,
            section.pointer.wrapping_sub(bias),
            section.flags
        );
        frame.render_widget(
            Paragraph::new(text).style(style),
            Rect::new(body.x, body.y + row as u16, body.width, 1),
        );
    }
}
