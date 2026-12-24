//! HIEW 8.63 ELF and Mach-O header tables over checked executable metadata.
//!
//! The column layouts are the ones HIEW 8.63 drew for the generated H21 corpus
//! (`docs/evidence/hiew-8.63-windows-header-workflows.json`). Type names that
//! the corpus does not contain are hiewbie's own labels.

use std::ops::Range;

use hiewbie_core::FileOffset;
use hiewbie_core::formats::{
    BinaryFormat, ElfProgram, ElfSection, Executable, FatSlice, FileLayout, ImageRange,
    MachOSection, MachOSegment, StructureKind,
};
use hiewbie_core::symbols::{ElfSymbolRow, MachOSymbolRow, SymbolTable};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::escaped_text;
use super::header_cells::{Cell, DecoderColumn, HeaderWindow, INVALID, cell};
use super::render::{FOCUSED_ROW, HEADER, PANEL, nested_table_surface, popup, render_name_list};
use super::symbol_table_filter::SymbolTableFilter;

/// HIEW draws the ELF program and section tables in a fixed 72x16 frame.
const ELF_TABLE_WIDTH: u16 = 72;
const ELF_TABLE_HEIGHT: u16 = 16;
/// The Mach-O section table is 70 columns wide and as tall as its rows.
pub(super) const MACHO_TABLE_WIDTH: u16 = 70;
const FLAG_VIEW_WIDTH: u16 = 69;
const SHT_NOBITS: u32 = 8;
const SHT_SYMTAB: u32 = 2;
const SHT_DYNSYM: u32 = 11;
/// HIEW draws SymTbl 12 columns narrower than the screen, except the fixed
/// 72-column ELF32 layout, and the ELF tables 6 rows shorter than the screen.
const SYMBOL_TABLE_MARGIN: u16 = 12;
const ELF_SYMBOL_TABLE_MARGIN: u16 = 6;
const OFFSET_OUT: &str = "═ Offset out ";

pub(super) fn is_elf(image: &Executable) -> bool {
    matches!(image.format, BinaryFormat::Elf32 | BinaryFormat::Elf64)
}

pub(super) fn is_macho(image: &Executable) -> bool {
    matches!(image.format, BinaryFormat::MachO32 | BinaryFormat::MachO64)
}

/// A tolerant reading of a universal file with no member to read: only its
/// member table, which F8 opens (UX register MACHO-03).
pub(super) fn is_universal_directory(image: &Executable) -> bool {
    is_macho(image)
        && image.inspection.as_deref().is_some_and(|inspection| {
            inspection.field("Fat.Magic").is_some() && inspection.field("MachO.Magic").is_none()
        })
}

/// The image-relative file range a program header stores, as document offsets.
fn stored_range(image: &Executable, offset: u64, size: u64) -> Option<(u64, u64)> {
    let start = image.slice.offset.get().checked_add(offset)?;
    let end = start.checked_add(size)?;
    let limit = image.slice.end().ok()?.get();
    (size != 0 && end <= limit).then_some((start, end))
}

/// HIEW 8.63 follows a table row to its stored file offset, even when the row
/// stores no bytes (an ELF TLS program header goes to its `p_offset`).
fn stored_offset(image: &Executable, offset: u64) -> Option<FileOffset> {
    (offset < image.slice.len)
        .then(|| image.slice.offset.get().checked_add(offset))
        .flatten()
        .map(FileOffset::new)
}

pub(super) fn elf_program_target(image: &Executable, program: &ElfProgram) -> Option<FileOffset> {
    stored_offset(image, program.offset)
}

pub(super) fn elf_section_target(image: &Executable, section: &ElfSection) -> Option<FileOffset> {
    stored_offset(image, section.offset)
}

pub(super) fn macho_section_target(
    image: &Executable,
    section: &MachOSection,
) -> Option<FileOffset> {
    stored_offset(image, u64::from(section.offset))
}

/// Zero-fill Mach-O sections store no bytes, so the cursor is never inside one.
fn macho_zero_fill(section: &MachOSection) -> bool {
    matches!(section.flags & 0xff, 1 | 0xc | 0x12)
}

fn contains(range: Option<(u64, u64)>, cursor: FileOffset) -> bool {
    range.is_some_and(|(start, end)| (start..end).contains(&cursor.get()))
}

pub(super) fn current_elf_program(image: &Executable, cursor: FileOffset) -> Option<usize> {
    image
        .elf_programs()
        .iter()
        .position(|row| contains(stored_range(image, row.offset, row.file_size), cursor))
}

pub(super) fn current_elf_section(image: &Executable, cursor: FileOffset) -> Option<usize> {
    image.elf_sections().iter().position(|row| {
        row.kind != 0
            && row.kind != SHT_NOBITS
            && contains(stored_range(image, row.offset, row.size), cursor)
    })
}

pub(super) fn current_macho_section(image: &Executable, cursor: FileOffset) -> Option<usize> {
    image.macho_sections().iter().position(|row| {
        !macho_zero_fill(row)
            && contains(stored_range(image, u64::from(row.offset), row.size), cursor)
    })
}

/// The table row whose section index is `index`, for SecTbl GoLink and GoInfo.
pub(super) fn elf_section_row(image: &Executable, index: u64) -> Option<usize> {
    let index = usize::try_from(index).ok()?;
    image
        .elf_sections()
        .iter()
        .position(|row| row.index == index)
}

fn program_type(kind: u32, wide: bool) -> String {
    let (long, short) = match kind {
        0 => ("NULL", "NULL"),
        1 => ("LOAD", "LOAD"),
        2 => ("DYNAMIC", "DYN"),
        3 => ("INTERP", "INTP"),
        4 => ("NOTE", "NOTE"),
        5 => ("SHLIB", "SHLB"),
        6 => ("PHDR", "PHDR"),
        7 => ("TLS", "TLS"),
        0x6474_e550 => ("EH_FRAME", "EHFR"),
        0x6474_e551 => ("STACK", "STCK"),
        0x6474_e552 => ("RELRO", "RELR"),
        0x6474_e553 => ("PROPERTY", "PROP"),
        _ if wide => return format!("{:04X}", kind & 0xffff),
        _ => return format!("{kind:08X}"),
    };
    (if wide { short } else { long }).to_owned()
}

fn section_type(kind: u32) -> String {
    match kind {
        0 => "NULL".into(),
        1 => "PROG".into(),
        2 => "SYM".into(),
        3 => "STR".into(),
        4 => "RELA".into(),
        5 => "HASH".into(),
        6 => "DYN".into(),
        7 => "NOTE".into(),
        8 => "BSS".into(),
        9 => "REL".into(),
        10 => "SHLB".into(),
        11 => "DSYM".into(),
        kind if kind < 100 => format!("({kind})"),
        _ => "????".into(),
    }
}

fn program_flags(flags: u32) -> String {
    [(4, 'R'), (2, 'W'), (1, 'X')]
        .into_iter()
        .map(|(bit, mark)| if flags & bit != 0 { mark } else { '.' })
        .collect()
}

fn section_flags(flags: u64) -> String {
    [(4, 'X'), (2, 'A'), (1, 'W')]
        .into_iter()
        .map(|(bit, mark)| if flags & bit != 0 { mark } else { '.' })
        .collect()
}

pub(super) fn wide_hex(value: u64) -> String {
    format!("{:08X}`{:08X}", value >> 32, value & 0xffff_ffff)
}

/// The rows of a tolerant reading's table (HDR-05): each row has a type, a
/// name, a sector in an NE segment table, or a size in an LE/LX object table.
pub(super) fn inspected_count(image: &Executable, table: &str) -> usize {
    (0..)
        .take_while(|index| {
            ["Type", "Name", "Sector", "VirtualSize"]
                .into_iter()
                .any(|field| cell(image, &format!("{table}[{index}].{field}")).is_some())
        })
        .count()
}

/// One value of a tolerant table row: the value when its bytes are stored,
/// and its hex digits with `??` for missing bytes.
fn listed(image: &Executable, name: &str, width: usize) -> (Option<u64>, String) {
    match cell(image, name) {
        Some(Cell::Value(value) | Cell::Invalid(value)) => {
            (Some(value), format!("{value:0width$X}"))
        }
        Some(missing) => (None, missing.hex(width)),
        None => (None, "?".repeat(width)),
    }
}

/// An address-width value of a tolerant row, split as `hi`lo` in ELF64.
fn listed_word(image: &Executable, name: &str, wide: bool) -> String {
    if wide {
        let text = listed(image, name, 16).1;
        format!("{}`{}", &text[..8], &text[8..])
    } else {
        listed(image, name, 8).1
    }
}

fn listed_decimal(image: &Executable, name: &str) -> String {
    listed(image, name, 1)
        .0
        .map_or_else(|| "?".to_owned(), |value| value.to_string())
}

/// A table row of a tolerant reading and the columns of the values that
/// fail their checks, which the table draws in red (HDR-05).
#[derive(Default)]
pub(super) struct MarkedRow {
    pub(super) text: String,
    pub(super) invalid: Vec<Range<usize>>,
}

impl From<String> for MarkedRow {
    fn from(text: String) -> Self {
        Self {
            text,
            invalid: Vec::new(),
        }
    }
}

/// Builds a [`MarkedRow`] from the fields of one table entry.
pub(super) struct Marker<'a> {
    image: &'a Executable,
    prefix: String,
    row: MarkedRow,
}

impl<'a> Marker<'a> {
    /// Start a row of the entry whose field names begin with `prefix`.
    pub(super) fn new(image: &'a Executable, prefix: String) -> Self {
        Self {
            image,
            prefix,
            row: MarkedRow::default(),
        }
    }

    pub(super) fn text(mut self, text: &str) -> Self {
        self.row.text.push_str(text);
        self
    }

    /// Append text derived from values that fail their checks.
    pub(super) fn marked(mut self, text: &str) -> Self {
        let start = self.row.text.chars().count();
        self.row.text.push_str(text);
        self.row.invalid.push(start..start + text.chars().count());
        self
    }

    /// Append the text that shows the entry's field `label`.
    pub(super) fn value(mut self, label: &str, text: &str) -> Self {
        let start = self.row.text.chars().count();
        self.row.text.push_str(text);
        let name = format!("{}{label}", self.prefix);
        if cell(self.image, &name).is_some_and(|cell| cell.is_invalid()) {
            self.row.invalid.push(start..start + text.chars().count());
        }
        self
    }

    pub(super) fn done(self) -> MarkedRow {
        self.row
    }
}

/// Split marked rows into the texts and marks that a table draws.
fn split_rows(rows: Vec<MarkedRow>) -> (Vec<String>, Vec<Vec<Range<usize>>>) {
    rows.into_iter().map(|row| (row.text, row.invalid)).unzip()
}

fn inspected_program_row(image: &Executable, index: usize, wide: bool) -> MarkedRow {
    let name = |label: &str| format!("Program[{index}].{label}");
    let kind = listed(image, &name("Type"), 4).0.map_or_else(
        || "?".repeat(if wide { 4 } else { 8 }),
        |kind| program_type(kind as u32, wide),
    );
    let flags = listed(image, &name("Flags"), 8)
        .0
        .map_or_else(|| "???".to_owned(), |flags| program_flags(flags as u32));
    let word = |label: &str| listed_word(image, &name(label), wide);
    let row = Marker::new(image, name(""))
        .text(&format!("{index:>5} "))
        .value(
            "Type",
            &format!("{kind:<width$}", width = if wide { 4 } else { 8 }),
        );
    if wide {
        row.text(" ")
            .value("Flags", &flags)
            .text(" ")
            .value("Offset", &word("Offset"))
            .text(" ")
            .value("VirtAddr", &word("VirtAddr"))
            .text(" ")
            .value("PhysAddr", &word("PhysAddr"))
            .text("  ")
            .done()
    } else {
        row.text(" ")
            .value("Offset", &word("Offset"))
            .text(" ")
            .value("VirtAddr", &word("VirtAddr"))
            .text(" ")
            .value("PhysAddr", &word("PhysAddr"))
            .text(" ")
            .value("FileSize", &word("FileSize"))
            .text(" ")
            .value("MemSize", &word("MemSize"))
            .text(" ")
            .value("Flags", &flags)
            .text(" ")
            .value(
                "Align",
                &format!("{:>5}", listed_decimal(image, &name("Align"))),
            )
            .text(" ")
            .done()
    }
}

/// A section name from the stored string table: `?` for a byte past the end
/// of the file, `.` for an unprintable byte, empty when it cannot be read.
fn inspected_name(image: &Executable, index: usize) -> String {
    image
        .inspection
        .as_deref()
        .and_then(|inspection| inspection.field(&format!("Section[{index}].Name")))
        .map_or_else(String::new, |field| {
            field
                .bytes
                .iter()
                .map(|byte| match byte {
                    None => '?',
                    Some(byte) if byte.is_ascii_graphic() => char::from(*byte),
                    Some(_) => '.',
                })
                .collect()
        })
}

fn inspected_section_row(image: &Executable, index: usize, wide: bool) -> MarkedRow {
    let name = |label: &str| format!("Section[{index}].{label}");
    let kind = listed(image, &name("Type"), 4)
        .0
        .map_or_else(|| "????".to_owned(), |kind| section_type(kind as u32));
    let flags = listed(image, &name("Flags"), 8)
        .0
        .map_or_else(|| "???".to_owned(), section_flags);
    let word = |label: &str| listed_word(image, &name(label), wide);
    let decimal = |label: &str| format!("{:>4}", listed_decimal(image, &name(label)));
    let text = inspected_name(image, index);
    let width = if wide { 17 } else { 12 };
    let row = Marker::new(image, name(""))
        .text(&format!("{index:>5} "))
        .value("Name", &format!("{:<width$}", clipped(&text, width)))
        .text(" ")
        .value("Type", &format!("{kind:<4}"))
        .text(" ")
        .value("Flags", &flags)
        .text(" ")
        .value("Addr", &word("Addr"))
        .text(" ")
        .value("Offset", &word("Offset"));
    if wide {
        row.text("  ").done()
    } else {
        row.text(" ")
            .value("Size", &word("Size"))
            .text(" ")
            .value("Link", &decimal("Link"))
            .text(" ")
            .value("Info", &decimal("Info"))
            .text(" ")
            .value("Align", &decimal("Align"))
            .text(" ")
            .done()
    }
}

/// Clip a name to its column, keeping the frame intact.
pub(super) fn clipped(name: &str, width: usize) -> String {
    escaped_text(name).chars().take(width).collect()
}

fn elf_program_row(program: &ElfProgram, wide: bool) -> String {
    let flags = program_flags(program.flags);
    if wide {
        format!(
            "{:>5} {:<4} {flags} {} {} {}  ",
            program.index,
            program_type(program.kind, true),
            wide_hex(program.offset),
            wide_hex(program.address),
            wide_hex(program.physical),
        )
    } else {
        format!(
            "{:>5} {:<8} {:08X} {:08X} {:08X} {:08X} {:08X} {flags} {:>5} ",
            program.index,
            program_type(program.kind, false),
            program.offset,
            program.address,
            program.physical,
            program.file_size,
            program.memory_size,
            program.alignment,
        )
    }
}

fn elf_section_row_text(section: &ElfSection, wide: bool) -> String {
    let flags = section_flags(section.flags);
    if wide {
        format!(
            "{:>5} {:<17} {:<4} {flags} {} {}  ",
            section.index,
            clipped(&section.name, 17),
            section_type(section.kind),
            wide_hex(section.address),
            wide_hex(section.offset),
        )
    } else {
        format!(
            "{:>5} {:<12} {:<4} {flags} {:08X} {:08X} {:08X} {:>4} {:>4} {:>4} ",
            section.index,
            clipped(&section.name, 12),
            section_type(section.kind),
            section.address,
            section.offset,
            section.size,
            section.link,
            section.info,
            section.alignment,
        )
    }
}

/// A Mach-O name of a tolerant reading up to its terminating zero: `?` for
/// a byte past the end of the file, `.` for an unprintable byte.
fn inspected_macho_name(image: &Executable, name: &str) -> String {
    image
        .inspection
        .as_deref()
        .and_then(|inspection| inspection.field(name))
        .map_or_else(String::new, |field| {
            field
                .bytes
                .iter()
                .take_while(|byte| **byte != Some(0))
                .map(|byte| match byte {
                    None => '?',
                    Some(byte) if byte.is_ascii_graphic() => char::from(*byte),
                    Some(_) => '.',
                })
                .collect()
        })
}

fn inspected_macho_section_row(image: &Executable, index: usize, wide: bool) -> MarkedRow {
    let name = |label: &str| format!("Section[{index}].{label}");
    let address = if wide {
        listed_word(image, &name("Address"), true)
    } else {
        format!("{:>17}", listed(image, &name("Address"), 8).1)
    };
    let alignment = listed(image, &name("Alignment"), 1)
        .0
        .and_then(|alignment| u32::try_from(alignment).ok())
        .and_then(|alignment| 1_u64.checked_shl(alignment))
        .map_or_else(|| "?".to_owned(), |bytes| bytes.to_string());
    // HIEW shows the size in eight digits in either width, as the checked
    // row does unless the value needs more. A size with no stored byte
    // keeps the column.
    let size = listed(image, &name("Size"), 8).1;
    let size = match size.split_at_checked(8) {
        Some((high, low)) if low.len() == 8 && (high == "00000000" || size == "?".repeat(16)) => {
            low.to_owned()
        }
        _ => size,
    };
    Marker::new(image, name(""))
        .text(" ")
        .value(
            "Name",
            &format!(
                "{:<16}",
                clipped(&inspected_macho_name(image, &name("Name")), 16)
            ),
        )
        .text(" ")
        .value("Address", &address)
        .text(" ")
        .value("Size", &size)
        .text(" ")
        .value("Offset", &listed(image, &name("Offset"), 8).1)
        .text(" ")
        .value("Alignment", &format!("{alignment:>4}"))
        .text(" ")
        .value("Flags", &listed(image, &name("Flags"), 8).1)
        .text(" ")
        .done()
}

fn inspected_macho_segment_row(image: &Executable, index: usize, wide: bool) -> MarkedRow {
    let name = |label: &str| format!("Segment[{index}].{label}");
    let access = |label: &str| {
        listed(image, &name(label), 8)
            .0
            .map_or_else(|| "???".to_owned(), |value| protection(value as u32))
    };
    let word = |label: &str| {
        if wide {
            listed_word(image, &name(label), true)
        } else {
            listed(image, &name(label), 8).1
        }
    };
    let text = clipped(&inspected_macho_name(image, &name("Name")), 16);
    let mut row = Marker::new(image, name(""))
        .text(" ")
        .value("Name", &format!("{text:<16}"))
        .text(" ")
        .value("Address", &word("Address"))
        .text(" ")
        .value("MemorySize", &word("MemorySize"))
        .text(" ");
    if !wide {
        row = row
            .value("Offset", &word("Offset"))
            .text(" ")
            .value("FileSize", &word("FileSize"))
            .text(" ");
    }
    row.value(
        "SectionCount",
        &format!("{:>5}", listed_decimal(image, &name("SectionCount"))),
    )
    .text(" ")
    .value("MaxProtection", &access("MaxProtection"))
    .text(" ")
    .value("Protection", &access("Protection"))
    .text(" ")
    .done()
}

fn macho_section_row(section: &MachOSection, wide: bool) -> String {
    let address = if wide {
        wide_hex(section.address)
    } else {
        format!("{:>17}", format!("{:08X}", section.address))
    };
    // The header stores the alignment as a power of two; HIEW shows the bytes.
    let alignment = 1_u64
        .checked_shl(section.alignment)
        .map_or_else(|| "?".to_owned(), |bytes| bytes.to_string());
    format!(
        " {:<16} {address} {:08X} {:08X} {alignment:>4} {:08X} ",
        clipped(&section.name, 16),
        section.size,
        section.offset,
        section.flags,
    )
}

/// Draw a HIEW table: column titles in the top border, rows inside, and the
/// cursor note in the bottom border.
#[expect(
    clippy::too_many_arguments,
    reason = "The table frame needs its geometry, titles, and rows together"
)]
pub(super) fn render_table<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    width: u16,
    height: u16,
    title: &'a str,
    footer: impl Into<Line<'a>>,
    rows: &[String],
    selected: usize,
) {
    let table = Table {
        width,
        height,
        title,
        footer: footer.into(),
    };
    render_marked_table(frame, area, table, rows, &[], selected);
}

/// The frame of a HIEW table.
struct Table<'a> {
    width: u16,
    height: u16,
    title: &'a str,
    footer: Line<'a>,
}

/// Draw a HIEW table whose rows may mark values that fail their checks
/// (HDR-05); `marks` holds the marked columns of each row.
fn render_marked_table(
    frame: &mut Frame<'_>,
    area: Rect,
    Table {
        width,
        height,
        title,
        footer,
    }: Table<'_>,
    rows: &[String],
    marks: &[Vec<Range<usize>>],
    selected: usize,
) {
    // HIEW centers a surface two columns wider on each side and one row taller
    // at the top and bottom than the frame, below the title row.
    let surface_width = width.saturating_add(4).min(area.width);
    let surface_height = height.saturating_add(2);
    let outer = Rect::new(
        area.x + (area.width - surface_width) / 2,
        area.y + 1 + area.height.saturating_sub(1 + surface_height) / 2,
        surface_width,
        surface_height,
    );
    let body = nested_table_surface(frame, area, outer, Line::from(title.to_owned()), footer);
    let visible = usize::from(body.height);
    // Views without a selection pass an index past the last row.
    let start = if selected < rows.len() {
        selected.saturating_sub(visible.saturating_sub(1))
    } else {
        0
    };
    for (row, text) in rows.iter().enumerate().skip(start).take(visible) {
        let y = body.y + (row - start) as u16;
        let style = if row == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        frame.render_widget(
            Paragraph::new(marked_line(text, marks.get(row).map_or(&[], Vec::as_slice)))
                .style(style),
            Rect::new(body.x, y, body.width, 1),
        );
    }
}

/// A row with its marked columns in red.
pub(super) fn marked_line(text: &str, marks: &[Range<usize>]) -> Line<'static> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans = Vec::new();
    let mut at = 0;
    for mark in marks {
        let (start, end) = (mark.start.min(chars.len()), mark.end.min(chars.len()));
        if start < at {
            continue;
        }
        spans.push(Span::raw(chars[at..start].iter().collect::<String>()));
        spans.push(Span::styled(
            chars[start..end].iter().collect::<String>(),
            Style::new().fg(INVALID),
        ));
        at = end;
    }
    spans.push(Span::raw(chars[at..].iter().collect::<String>()));
    Line::from(spans)
}

pub(super) fn render_elf_programs(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    let wide = image.format == BinaryFormat::Elf64;
    let title = if wide {
        "═ Num Type Flg      Offset            VirtAddr          PhysAddr "
    } else {
        "═ Num Type      Offset  VirtAddr PhysAddr FileSize MemSize  Flg  Algn"
    };
    let (rows, marks) = if image.inspection.is_some() {
        split_rows(
            (0..inspected_count(image, "Program"))
                .map(|index| inspected_program_row(image, index, wide))
                .collect(),
        )
    } else {
        let rows: Vec<String> = image
            .elf_programs()
            .iter()
            .map(|program| elf_program_row(program, wide))
            .collect();
        (rows, Vec::new())
    };
    let footer = if current_elf_program(image, cursor).is_some() {
        ""
    } else {
        OFFSET_OUT
    };
    let table = Table {
        width: ELF_TABLE_WIDTH,
        height: ELF_TABLE_HEIGHT,
        title,
        footer: footer.into(),
    };
    render_marked_table(frame, area, table, &rows, &marks, selected);
}

pub(super) fn render_elf_sections(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    let wide = image.format == BinaryFormat::Elf64;
    let title = if wide {
        "═ Num Name              Type Flg      VirtAddr          Offset "
    } else {
        "═ Num     Name     Type Flg VirtAddr  Offset    Size   Link Info Algn"
    };
    let (rows, marks) = if image.inspection.is_some() {
        split_rows(
            (0..inspected_count(image, "Section"))
                .map(|index| inspected_section_row(image, index, wide))
                .collect(),
        )
    } else {
        let rows: Vec<String> = image
            .elf_sections()
            .iter()
            .map(|section| elf_section_row_text(section, wide))
            .collect();
        (rows, Vec::new())
    };
    let footer = if current_elf_section(image, cursor).is_some() {
        ""
    } else {
        OFFSET_OUT
    };
    let table = Table {
        width: ELF_TABLE_WIDTH,
        height: ELF_TABLE_HEIGHT,
        title,
        footer: footer.into(),
    };
    render_marked_table(frame, area, table, &rows, &marks, selected);
}

pub(super) fn render_macho_sections(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    let wide = image.format == BinaryFormat::MachO64;
    let (rows, marks) = if image.inspection.is_some() {
        split_rows(
            (0..inspected_count(image, "Section"))
                .map(|index| inspected_macho_section_row(image, index, wide))
                .collect(),
        )
    } else {
        let rows: Vec<String> = image
            .macho_sections()
            .iter()
            .map(|section| macho_section_row(section, wide))
            .collect();
        (rows, Vec::new())
    };
    let footer = if current_macho_section(image, cursor).is_some() {
        ""
    } else {
        OFFSET_OUT
    };
    let table = Table {
        width: MACHO_TABLE_WIDTH,
        height: fitted_height(area, rows.len()),
        title: "═  Section name     Memory address    Size    Offset  Algn   Attr  ",
        footer: footer.into(),
    };
    render_marked_table(frame, area, table, &rows, &marks, selected);
}

/// A table title: the column labels at their row offsets in a top border
/// that HIEW leaves blank between the first and last cells.
pub(super) fn titled(width: u16, labels: &[(usize, &str)]) -> String {
    let width = usize::from(width).saturating_sub(2);
    let mut line: Vec<char> = std::iter::once('═')
        .chain(std::iter::repeat_n(' ', width.saturating_sub(2)))
        .chain(std::iter::once('═'))
        .collect();
    for (at, label) in labels {
        for (cell, glyph) in line.iter_mut().skip(*at).zip(label.chars()) {
            *cell = glyph;
        }
    }
    line.into_iter().collect()
}

/// Hiewbie's load regions (UX register HDR-02) in the Mach-O table frame
/// over the header.
pub(super) fn render_regions(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    let rows: Vec<String> = image
        .regions
        .iter()
        .map(|region| {
            let flags: String = [
                (region.readable, 'r'),
                (region.writable, 'w'),
                (region.executable, 'x'),
            ]
            .into_iter()
            .map(|(set, mark)| if set { mark } else { '-' })
            .collect();
            format!(
                " {:<16} {} {:08X} {:08X} {:08X} {flags}",
                clipped(&region.name, 16),
                wide_hex(region.address.get()),
                region.memory_size,
                region.file.offset.get(),
                region.file.len,
            )
        })
        .collect();
    let inside = image
        .regions
        .iter()
        .any(|region| region.file.contains(cursor));
    render_table(
        frame,
        area,
        MACHO_TABLE_WIDTH,
        fitted_height(area, rows.len()),
        &titled(
            MACHO_TABLE_WIDTH,
            &[
                (3, "Region name"),
                (18, "Memory address"),
                (36, "MemSize"),
                (45, "FileOffs"),
                (54, "FileSize"),
                (63, "Flg"),
            ],
        ),
        if inside { "" } else { OFFSET_OUT },
        &rows,
        selected,
    );
}

/// One file range as start kind, start, size and description.
pub(super) fn file_range_row(range: &ImageRange) -> String {
    let (kind, start, len, text) = match range {
        ImageRange::File { range, kind } => ("FO", range.offset.get(), range.len, kind.to_string()),
        ImageRange::ZeroFill {
            address,
            len,
            region_index,
        } => (
            "VA",
            address.get(),
            *len,
            format!("Zero-fill in region {region_index}"),
        ),
        ImageRange::DosAllocation { load_offset, len } => (
            "LM",
            *load_offset,
            *len,
            "DOS minimum allocation".to_owned(),
        ),
        ImageRange::NetWareUninitializedData { data_offset, len } => (
            "DS",
            *data_offset,
            *len,
            "NetWare uninitialized data".to_owned(),
        ),
    };
    format!(" {kind} {} {len:08X} {text}", wide_hex(start))
}

/// Hiewbie's file ranges (UX register HDR-03) in the same table. `None`
/// means the snapshot no longer matches the document.
pub(super) fn render_file_ranges(
    frame: &mut Frame<'_>,
    area: Rect,
    layout: Option<&FileLayout>,
    selected: usize,
) {
    let (rows, footer) = match layout {
        Some(layout) => (
            layout.ranges().iter().map(file_range_row).collect(),
            if layout.inventory_incomplete() {
                "═ Incomplete "
            } else {
                ""
            },
        ),
        None => (Vec::new(), "═ Stale: press G "),
    };
    render_table(
        frame,
        area,
        MACHO_TABLE_WIDTH,
        fitted_height(area, rows.len().max(1)),
        &titled(
            MACHO_TABLE_WIDTH,
            &[(4, "Start"), (22, "Size"), (31, "Range")],
        ),
        footer,
        &rows,
        selected,
    );
}

/// HIEW shows Mach-O protections as lowercase `rwx`, with `-` for a clear bit.
fn protection(value: u32) -> String {
    [(1, 'r'), (2, 'w'), (4, 'x')]
        .into_iter()
        .map(|(bit, mark)| if value & bit != 0 { mark } else { '-' })
        .collect()
}

fn macho_segment_row(segment: &MachOSegment, wide: bool) -> String {
    let protections = format!(
        "{} {}",
        protection(segment.max_protection),
        protection(segment.protection)
    );
    if wide {
        format!(
            " {:<16} {} {} {:>5} {protections} ",
            clipped(&segment.name, 16),
            wide_hex(segment.address),
            wide_hex(segment.memory_size),
            segment.sections,
        )
    } else {
        format!(
            " {:<16} {:08X} {:08X} {:08X} {:08X} {:>5} {protections} ",
            clipped(&segment.name, 16),
            segment.address,
            segment.memory_size,
            segment.offset,
            segment.file_size,
            segment.sections,
        )
    }
}

pub(super) fn current_macho_segment(image: &Executable, cursor: FileOffset) -> Option<usize> {
    image
        .macho_segments()
        .iter()
        .position(|row| contains(stored_range(image, row.offset, row.file_size), cursor))
}

pub(super) fn macho_segment_target(
    image: &Executable,
    segment: &MachOSegment,
) -> Option<FileOffset> {
    stored_offset(image, segment.offset)
}

pub(super) fn render_macho_segments(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
    cursor: FileOffset,
) {
    let wide = image.format == BinaryFormat::MachO64;
    let title = if wide {
        "═  Segment name     Memory address    Memory Size     NSect Max Ini"
    } else {
        "═  Segment name    MemAddr  MemSize FileOffs FileSize NSect Max Ini"
    };
    let (rows, marks) = if image.inspection.is_some() {
        split_rows(
            (0..inspected_count(image, "Segment"))
                .map(|index| inspected_macho_segment_row(image, index, wide))
                .collect(),
        )
    } else {
        let rows: Vec<String> = image
            .macho_segments()
            .iter()
            .map(|segment| macho_segment_row(segment, wide))
            .collect();
        (rows, Vec::new())
    };
    let footer = if current_macho_segment(image, cursor).is_some() {
        ""
    } else {
        OFFSET_OUT
    };
    let table = Table {
        width: MACHO_TABLE_WIDTH,
        height: fitted_height(area, rows.len()),
        title,
        footer: footer.into(),
    };
    render_marked_table(frame, area, table, &rows, &marks, selected);
}

pub(super) fn fitted_height(area: Rect, rows: usize) -> u16 {
    u16::try_from(rows)
        .unwrap_or(u16::MAX)
        .saturating_add(2)
        .min(area.height.saturating_sub(4))
}

/// HIEW 8.63's names of the `mach_header` flag bits, by bit number. Higher
/// bits have no name, and `SUBSECTIONS_VIA_SYMBOLS` loses its last letter to
/// the 22-column name.
const HEADER_FLAGS: [&str; 25] = [
    "NOUNDEFS",
    "INCRLINK",
    "DYLDLINK",
    "BINDATLOAD",
    "PREBOUND",
    "SPLIT_SEGS",
    "LAZY_INIT",
    "TWOLEVEL",
    "FORCE_FLAT",
    "NOMULTIDEFS",
    "NOFIXPREBINDING",
    "PREBINDABLE",
    "ALLMODSBOUND",
    "SUBSECTIONS_VIA_SYMBOLS",
    "CANONICAL",
    "WEAK_DEFINES",
    "BINDS_TO_WEAK",
    "ALLOW_STACK_EXECUTION",
    "ROOT_SAFE",
    "SETUID_SAFE",
    "MH_NO_REEXPORTED_DYLIB",
    "PIE",
    "DEAD_STRIPPABLE_DYLIB",
    "HAS_TLV_DESCRIPTORS",
    "NO_HEAP_EXECUTION",
];

/// Section attributes that the user sets (left column) and that the linker sets
/// (right column, before the section type).
const SECTION_USER_ATTRIBUTES: [(u32, &str); 7] = [
    (0x8000_0000, "PURE_INSTRUCTIONS"),
    (0x4000_0000, "NO_TOC"),
    (0x2000_0000, "STRIP_STATIC_SYMS"),
    (0x1000_0000, "NO_DEAD_STRIP"),
    (0x0800_0000, "LIVE_SUPPORT"),
    (0x0400_0000, "SELF_MODIFYING_CODE"),
    (0x0200_0000, "DEBUG"),
];
const SECTION_SYSTEM_ATTRIBUTES: [(u32, &str); 3] = [
    (0x400, "SOME_INSTRUCTIONS"),
    (0x200, "EXT_RELOC"),
    (0x100, "LOC_RELOC"),
];
const SECTION_TYPES: [&str; 23] = [
    "REGULAR",
    "ZEROFILL",
    "CSTRING_LITERALS",
    "4BYTE_LITERALS",
    "8BYTE_LITERALS",
    "LITERAL_POINTERS",
    "NON_LAZY_SYMBOL_POINTERS",
    "LAZY_SYMBOL_POINTERS",
    "SYMBOL_STUBS",
    "MOD_INIT_FUNC_POINTERS",
    "MOD_TERM_FUNC_POINTERS",
    "COALESCED",
    "GB_ZEROFILL",
    "INTERPOSING",
    "16BYTE_LITERALS",
    "DTRACE_DOF",
    "LAZY_DYLIB_SYMBOL_POINTERS",
    "THREAD_LOCAL_REGULAR",
    "THREAD_LOCAL_ZEROFILL",
    "THREAD_LOCAL_VARIABLES",
    "THREAD_LOCAL_VARIABLE_POINTERS",
    "THREAD_LOCAL_INIT_FUNCTION_POINTERS",
    "INIT_FUNC_OFFSETS",
];
const SEGMENT_FLAGS: [(u32, &str); 5] = [
    (0x1, "HIGHVM"),
    (0x2, "FVMLIB"),
    (0x4, "NORELOC"),
    (0x8, "PROTECTED_VERSION_1"),
    (0x10, "READ_ONLY"),
];

/// A stored 32-bit `mach_header` field that passes its check.
fn macho_field(image: &Executable, name: &str) -> Option<u32> {
    cell(image, name)
        .and_then(|cell| cell.value())
        .and_then(|value| u32::try_from(value).ok())
}

/// The stored `mach_header.flags` value.
pub(super) fn macho_flags(image: &Executable) -> Option<u32> {
    macho_field(image, "MachO.Flags")
}

/// HIEW 8.63 draws the Mach-O header in a 42-column frame: one column of
/// labels, with the values from frame column 23.
const MACHO_HEADER_WIDTH: u16 = 46;
const MACHO_LABEL_WIDTH: usize = 20;
/// LdCmd is as wide as its longest name, and never narrower than 16 columns.
const LOAD_COMMAND_NAME_WIDTH: usize = 16;

const MACHO_FILE_TYPES: [&str; 11] = [
    "OBJECT",
    "EXECUTE",
    "FVMLIB",
    "CORE",
    "PRELOAD",
    "DYLIB",
    "DYLINKER",
    "BUNDLE",
    "DYLIB_STUB",
    "DSYM",
    "KEXT_BUNDLE",
];

/// HIEW 8.63 opens only x86 and x86-64 Mach-O files. The other names are the
/// `CPU_TYPE_` constants of `<mach/machine.h>` (UX register MACHO-01).
fn macho_cpu(cpu: u32) -> String {
    let name = match cpu {
        7 => "X86",
        0x0100_0007 => "X86_64",
        6 => "MC680x0",
        10 => "MC98000",
        11 => "HPPA",
        12 => "ARM",
        0x0100_000c => "ARM64",
        0x0200_000c => "ARM64_32",
        13 => "MC88000",
        14 => "SPARC",
        15 => "I860",
        18 => "POWERPC",
        0x0100_0012 => "POWERPC64",
        _ => return format!("{cpu:08X}"),
    };
    name.to_owned()
}

/// HIEW 8.63 names only the x86 `ALL` subtype, with the `LIB64` capability bit.
fn macho_subtype(cpu: u32, subtype: u32) -> String {
    let x86 = cpu & 0x00ff_ffff == 7;
    match (x86, subtype) {
        (true, 3) => "I386_ALL".to_owned(),
        (true, 0x8000_0003) => "LIB64|I386_ALL".to_owned(),
        _ => format!("{subtype:08X}"),
    }
}

fn macho_file_type(kind: u32) -> String {
    kind.checked_sub(1)
        .and_then(|index| MACHO_FILE_TYPES.get(index as usize))
        .map_or_else(|| format!("{kind:08X}"), |name| (*name).to_owned())
}

/// The label and value rows of HIEW's Mach-O header window, and whether
/// each value fails its check. A checked image stores every field; a
/// tolerant reading shows `??` for missing bytes (HDR-05).
fn macho_header_rows(image: &Executable) -> Vec<(&'static str, String, bool)> {
    let shown = |name, show: &dyn Fn(u32) -> String| match cell(image, name) {
        None => (String::new(), false),
        Some(Cell::Value(value)) => (show(value as u32), false),
        Some(Cell::Invalid(value)) => (show(value as u32), true),
        Some(missing @ Cell::Missing(_)) => (missing.hex(0), false),
    };
    let hex = |name| shown(name, &|value| format!("{value:08X}"));
    let cpu = macho_field(image, "MachO.CpuType");
    // The subtype is named for its CPU; without a known CPU it is hex.
    let machine = shown("MachO.CpuSubtype", &|subtype| {
        cpu.map_or_else(
            || format!("{subtype:08X}"),
            |cpu| macho_subtype(cpu, subtype),
        )
    });
    let mut rows = vec![
        ("Magic:", hex("MachO.Magic")),
        ("CPU:", shown("MachO.CpuType", &macho_cpu)),
        ("Machine:", machine),
        ("Filetype:", shown("MachO.FileType", &macho_file_type)),
        (
            "Load commands count:",
            shown("MachO.CommandCount", &|count| count.to_string()),
        ),
        (
            "Load commands size:",
            shown("MachO.CommandBytes", &|size| format!("{size:08X}/{size}")),
        ),
        ("Flags:", hex("MachO.Flags")),
    ];
    if image.format == BinaryFormat::MachO64 {
        rows.push(("Reserved:", hex("MachO.Reserved")));
    }
    rows.into_iter()
        .map(|(label, (value, invalid))| (label, value, invalid))
        .collect()
}

/// HIEW 8.63's Mach-O header window, in the same dimmed-shadow surface as the
/// PE summary.
pub(super) fn render_macho_header(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    decoder: &str,
) {
    let rows = macho_header_rows(image);
    let body = HeaderWindow {
        width: MACHO_HEADER_WIDTH,
        rows: rows.len() as u16,
        title: Line::default(),
        label: "Decoder:",
        decoder,
        column: DecoderColumn::Start(2 + MACHO_LABEL_WIDTH as u16),
    }
    .render(frame, area);
    for (y, (label, value, invalid)) in (body.y..body.bottom()).zip(rows) {
        let value = if invalid {
            Span::styled(value, PANEL.fg(INVALID))
        } else {
            Span::raw(value)
        };
        let line = Line::from(vec![
            Span::raw(format!(" {label:<MACHO_LABEL_WIDTH$} ")),
            value,
        ]);
        frame.render_widget(
            Paragraph::new(line).style(PANEL),
            Rect::new(body.x, y, body.width, 1),
        );
    }
}

/// HIEW 8.63's ELF header window is 54 columns inside a 58-column panel.
const ELF_HEADER_WIDTH: u16 = 58;
/// Values start 37 columns into the body. A 64-bit address or offset starts
/// nine columns earlier, so that its low half lines up with the 32-bit values.
const ELF_VALUE_COLUMN: usize = 36;
const ELF_WIDE_VALUE_COLUMN: usize = 27;

/// `e_type` names as HIEW 8.63 prints them; other values in decimal.
fn elf_type(kind: u64) -> String {
    match kind {
        0 => "None".to_owned(),
        1 => "Relocatable".to_owned(),
        2 => "Executable".to_owned(),
        3 => "Shared object".to_owned(),
        4 => "Core".to_owned(),
        other => format!("({other})"),
    }
}

/// `e_machine` names. HIEW 8.63 opens only the first three; the others
/// follow UX register ELF-01.
fn elf_machine(machine: u64) -> String {
    let name = match machine {
        3 => "Intel 386",
        62 => "x86-64",
        40 => "ARM",
        2 => "SPARC",
        8 => "MIPS",
        20 => "PowerPC",
        21 => "PowerPC64",
        22 => "S/390",
        43 => "SPARC V9",
        50 => "IA-64",
        183 => "AArch64",
        243 => "RISC-V",
        258 => "LoongArch",
        other => return format!("({other})"),
    };
    name.to_owned()
}

/// A label, its value, the body column where the value starts, and whether
/// the value fails its check.
type ElfRow = (&'static str, String, usize, bool);

/// The two rows below the entry point of a file whose entry point names a
/// function descriptor: that it does, and the code address in it, or whether
/// the address is missing.
pub(super) fn descriptor_rows(
    image: &Executable,
    show: impl Fn(u64) -> String,
) -> Option<[(&'static str, String, bool); 2]> {
    let (code, missing) = match image.entry_descriptor()? {
        Ok(code) => (show(code.get()), false),
        Err(_) => ("Unresolved".to_owned(), true),
    };
    Some([
        ("Entry descriptor", "Yes".to_owned(), false),
        ("Code entry point", code, missing),
    ])
}

fn elf_header_rows(image: &Executable) -> Vec<ElfRow> {
    let wide = image.format == BinaryFormat::Elf64;
    // A checked image stores every field; a tolerant reading shows `??` for
    // missing bytes and keeps a failing value in red (HDR-05).
    let shown = |name, show: fn(u64) -> String| match cell(image, name) {
        None => (String::new(), false),
        Some(Cell::Value(value)) => (show(value), image.elf_header_note(name).is_some()),
        Some(Cell::Invalid(value)) => (show(value), true),
        Some(missing @ Cell::Missing(_)) => (missing.hex(0), false),
    };
    let row = |label, (value, invalid)| (label, value, ELF_VALUE_COLUMN, invalid);
    let decimal = |label, name| row(label, shown(name, |value| value.to_string()));
    let word = |label, name| row(label, shown(name, |value| format!("{value:08X}")));
    // The entry point and table offsets use the class's address width.
    let address = |label, name| {
        let (value, invalid) = shown(name, |value| format!("{value:08X}"));
        if wide && !value.is_empty() {
            let value = format!("{value:0>16}");
            (
                label,
                format!("{}`{}", &value[..8], &value[8..]),
                ELF_WIDE_VALUE_COLUMN,
                invalid,
            )
        } else {
            (label, value, ELF_VALUE_COLUMN, invalid)
        }
    };
    let mut rows = vec![
        row(
            "File class",
            shown("ELF.Class", |class| match class {
                1 => "32-bit".to_owned(),
                2 => "64-bit".to_owned(),
                other => format!("({other})"),
            }),
        ),
        row(
            "Data encoding",
            shown("ELF.Data", |data| match data {
                1 => "Little endian".to_owned(),
                2 => "Big endian".to_owned(),
                other => format!("({other})"),
            }),
        ),
        row(
            "File version",
            shown("ELF.IdentificationVersion", |version| {
                format!("{version:02X}")
            }),
        ),
        row("Type", shown("ELF.Type", elf_type)),
        row("Machine", shown("ELF.Machine", elf_machine)),
        word("Module version", "ELF.HeaderVersion"),
        address("Entry point", "ELF.Entry"),
        word("Flags", "ELF.Flags"),
        address("Program header table", "ELF.ProgramHeaderOffset"),
        decimal("        entry size", "ELF.ProgramHeaderEntrySize"),
        decimal("        entry count", "ELF.ProgramHeaderCount"),
        address("Section header table", "ELF.SectionHeaderOffset"),
        decimal("        entry size", "ELF.SectionHeaderEntrySize"),
        decimal("        entry count", "ELF.SectionHeaderCount"),
        decimal("Size of header", "ELF.HeaderSize"),
        decimal("String table index", "ELF.SectionNameIndex"),
    ];
    let split = |value| format!("{:08X}`{:08X}", value >> 32, value & 0xFFFF_FFFF);
    if let Some(descriptor) = descriptor_rows(image, split) {
        let entry = rows.iter().position(|row| row.0 == "Entry point");
        let below = entry.map_or(rows.len(), |index| index + 1);
        rows.splice(
            below..below,
            descriptor.map(|(label, value, missing)| {
                let column = if value.len() > 16 {
                    ELF_WIDE_VALUE_COLUMN
                } else {
                    ELF_VALUE_COLUMN
                };
                (label, value, column, missing)
            }),
        );
    }
    rows
}

/// HIEW 8.63's ELF header window, in the same dimmed-shadow surface as the
/// PE summary.
pub(super) fn render_elf_header(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    decoder: &str,
) {
    let rows = elf_header_rows(image);
    let body = HeaderWindow {
        width: ELF_HEADER_WIDTH,
        rows: rows.len() as u16,
        title: Line::default(),
        label: "Decoder",
        decoder,
        column: DecoderColumn::Start(1 + ELF_VALUE_COLUMN as u16),
    }
    .render(frame, area);
    for ((label, value, column, invalid), y) in rows.into_iter().zip(body.y..body.bottom()) {
        let value = if invalid {
            Span::styled(value, PANEL.fg(INVALID))
        } else {
            Span::raw(value)
        };
        let line = Line::from(vec![Span::raw(format!(" {label:<column$}")), value]);
        frame.render_widget(
            Paragraph::new(line).style(PANEL),
            Rect::new(body.x, y, body.width, 1),
        );
    }
}

/// HIEW 8.63's LdCmd name: the `LC_` constant without its prefix, ignoring the
/// `LC_REQ_DYLD` bit, or the remaining value in hex.
fn load_command_name(kind: u32) -> String {
    let name = match kind & 0x7fff_ffff {
        0x1 => "SEGMENT",
        0x2 => "SYMTAB",
        0x3 => "SYMSEG",
        0x4 => "THREAD",
        0x5 => "UNIXTHREAD",
        0x6 => "LOADFVMLIB",
        0x7 => "IDFVMLIB",
        0x8 => "IDENT",
        0x9 => "FVMFILE",
        0xa => "PREPAGE",
        0xb => "DYSYMTAB",
        0xc => "LOAD_DYLIB",
        0xd => "ID_DYLIB",
        0xe => "LOAD_DYLINKER",
        0xf => "ID_DYLINKER",
        0x10 => "PREBOUND_DYLIB",
        0x11 => "ROUTINES",
        0x12 => "SUB_FRAMEWORK",
        0x13 => "SUB_UMBRELLA",
        0x14 => "SUB_CLIENT",
        0x15 => "SUB_LIBRARY",
        0x16 => "TWOLEVEL_HINTS",
        0x17 => "PREBIND_CKSUM",
        0x18 => "LOAD_WEAK_DYLIB",
        0x19 => "SEGMENT_64",
        0x1a => "ROUTINES_64",
        0x1b => "UUID",
        0x1c => "RPATH",
        0x1d => "CODE_SIGNATURE",
        0x1e => "SEGMENT_SPLIT_INFO",
        0x1f => "REEXPORT_DYLIB",
        0x20 => "LAZY_LOAD_DYLIB",
        0x21 => "ENCRYPTION_INFO",
        0x22 => "DYLD_INFO",
        0x23 => "LOAD_UPWARD_DYLIB",
        0x24 => "VERSION_MIN_MACOSX",
        0x25 => "VERSION_MIN_IPHONEOS",
        0x26 => "FUNCTION_STARTS",
        0x27 => "DYLD_ENVIRONMENT",
        0x28 => "MAIN",
        0x29 => "DATA_IN_CODE",
        0x2a => "SOURCE_VERSION",
        0x2b => "DYLIB_CODE_SIGN_DRS",
        0x2c => "ENCRYPTION_INFO_64",
        other => return format!("{other:08X}"),
    };
    name.to_owned()
}

/// The stored type of each load command, in file order, as LdCmd lists them.
fn load_command_kinds(image: &Executable) -> Vec<u32> {
    image
        .fields
        .iter()
        .filter(|field| field.name.starts_with("Command[") && field.name.ends_with("].Type"))
        .filter_map(|field| u32::try_from(field.value).ok())
        .collect()
}

/// Whether a tolerant Mach-O reading (HDR-05) read every declared load
/// command and every declared section header.
pub(super) fn macho_commands_complete(image: &Executable) -> bool {
    let Some(count) = cell(image, "MachO.CommandCount").and_then(|count| count.value()) else {
        return false;
    };
    let read = inspected_count(image, "Command");
    let valid = |name: String| cell(image, &name).is_some_and(|cell| cell.value().is_some());
    u64::try_from(read).is_ok_and(|read| read == count)
        && (0..read).all(|index| valid(format!("Command[{index}].Size")))
        && (0..inspected_count(image, "Segment"))
            .all(|index| valid(format!("Segment[{index}].SectionCount")))
}

/// Where the selected load command of a tolerant reading (HDR-05) starts,
/// when the file stores its first byte.
pub(super) fn inspected_command(image: &Executable, selected: usize) -> Option<FileOffset> {
    let field = image
        .inspection
        .as_deref()?
        .field(&format!("Command[{selected}].Type"))?;
    field
        .bytes
        .first()
        .copied()
        .flatten()
        .map(|_| field.range.offset)
}

/// The LdCmd names: the checked commands, or the commands that a tolerant
/// reading stores, with `??` for missing bytes (HDR-05).
fn load_command_names(image: &Executable) -> Vec<String> {
    if image.inspection.is_none() {
        return load_command_kinds(image)
            .into_iter()
            .map(load_command_name)
            .collect();
    }
    (0..inspected_count(image, "Command"))
        .map(
            |index| match cell(image, &format!("Command[{index}].Type")) {
                Some(Cell::Value(kind) | Cell::Invalid(kind)) => load_command_name(kind as u32),
                Some(missing) => missing.hex(8),
                None => String::new(),
            },
        )
        .collect()
}

/// HIEW 8.63's LdCmd list over the header, sized to the longest name.
/// HIEW 8.63's universal member table, which it shows before the first
/// screen. Hiewbie opens it over the header with S (UX register MACHO-02).
const MEMBER_TITLE: &str = "═ Offset    Size   Align  Cputype   CpuSubtype  ═";
const MEMBER_WIDTH: u16 = 51;

/// One member as HIEW lists it: offset, size, alignment in bytes, CPU type
/// and subtype. The CPU type has the Mach-O header window's names.
pub(super) fn universal_member_row(slice: &FatSlice) -> String {
    // HIEW's column holds five digits; a larger alignment shows its power.
    let alignment = if slice.alignment <= 99_999 {
        slice.alignment.to_string()
    } else {
        format!("2^{}", slice.alignment.trailing_zeros())
    };
    let cpu = format!("{:>8}", macho_cpu(slice.cpu_type));
    let gap = 15_usize.saturating_sub(cpu.chars().count()).max(1);
    format!(
        "{:08X} {:08X} {alignment:>5} {cpu}{:gap$}{:08X}",
        slice.file.offset.get(),
        slice.file.len,
        "",
        slice.cpu_subtype,
    )
}

/// The members of a universal file: the checked ones, or the directory
/// rows that a tolerant reading stores (UX register HDR-05).
pub(super) fn member_count(image: &Executable) -> usize {
    if image.inspection.is_none() {
        return image.slices.len();
    }
    (0..)
        .take_while(|index| cell(image, &format!("Fat[{index}].CpuType")).is_some())
        .count()
}

/// A member row of a tolerant reading: `??` for a byte past the end of
/// the file and a value that fails its check in red.
fn inspected_member_row(image: &Executable, index: usize) -> MarkedRow {
    let name = |label: &str| format!("Fat[{index}].{label}");
    let alignment = match listed(image, &name("Alignment"), 1).0 {
        Some(power) if power < 17 => (1_u64 << power).to_string(),
        Some(power) => format!("2^{power}"),
        None => "??".to_owned(),
    };
    let cpu = listed(image, &name("CpuType"), 8);
    let cpu = format!("{:>8}", cpu.0.map_or(cpu.1, |cpu| macho_cpu(cpu as u32)));
    let gap = 15_usize.saturating_sub(cpu.chars().count()).max(1);
    Marker::new(image, name(""))
        .value("Offset", &listed(image, &name("Offset"), 8).1)
        .text(" ")
        .value("Size", &listed(image, &name("Size"), 8).1)
        .text(" ")
        .value("Alignment", &format!("{alignment:>5}"))
        .text(" ")
        .value("CpuType", &cpu)
        .text(&" ".repeat(gap))
        .value("CpuSubtype", &listed(image, &name("CpuSubtype"), 8).1)
        .done()
}

pub(super) fn render_universal_members(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
) {
    let rows: Vec<MarkedRow> = if image.inspection.is_some() {
        (0..member_count(image))
            .map(|index| inspected_member_row(image, index))
            .collect()
    } else {
        image
            .slices
            .iter()
            .map(|slice| MarkedRow::from(universal_member_row(slice)))
            .collect()
    };
    let height = fitted_height(area, rows.len());
    // Centered below the title row, as render_table places its frame.
    let surface_width = MEMBER_WIDTH.saturating_add(4).min(area.width);
    let surface_height = height.saturating_add(2);
    let outer = Rect::new(
        area.x + (area.width - surface_width) / 2,
        area.y + 1 + area.height.saturating_sub(1 + surface_height) / 2,
        surface_width,
        surface_height,
    );
    let body = nested_table_surface(
        frame,
        area,
        outer,
        Line::from(MEMBER_TITLE),
        Line::default(),
    );
    let visible = usize::from(body.height);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    // HIEW highlights the row text and keeps one frame-colored cell on each
    // side.
    let row_area = |y| Rect::new(body.x.saturating_add(1), y, body.width.saturating_sub(2), 1);
    for (row, member) in rows.iter().enumerate().skip(start).take(visible) {
        let style = if row == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        let y = body.y + (row - start) as u16;
        frame.render_widget(
            Paragraph::new(marked_line(&member.text, &member.invalid)).style(style),
            row_area(y),
        );
    }
}

pub(super) fn render_elf_libraries(
    frame: &mut Frame<'_>,
    area: Rect,
    symbols: Option<&SymbolTable>,
    selected: usize,
) {
    let rows = symbols.map_or(&[][..], SymbolTable::elf_library_rows);
    let unnamed = symbols.is_some() && rows.is_empty();
    let labels = || {
        rows.iter()
            .map(String::as_str)
            .chain(unnamed.then_some("[No interpreter]"))
    };
    // HIEW leaves six columns on either side of a clipped frame. A
    // continuation mark occupies the right padding cell, outside the name.
    let max_width = area.width.saturating_sub(16);
    let mut width = 16.min(max_width);
    for label in labels() {
        if width == max_width {
            break;
        }
        let cells = Line::from(escaped_text(label)).width();
        width = width.max(cells.min(usize::from(max_width)) as u16);
    }
    let outer = popup(area, width + 8, area.height.saturating_sub(4));
    let body = nested_table_surface(
        frame,
        area,
        outer,
        Line::from(" Need library ").centered(),
        Line::default(),
    );
    let visible = usize::from(body.height);
    let first = selected.saturating_sub(visible.saturating_sub(1));
    let width = body.width.saturating_sub(2);
    if width == 0 {
        return;
    }
    for (row, label) in labels().skip(first).take(visible).enumerate() {
        let style = if first + row == selected {
            FOCUSED_ROW
        } else {
            HEADER.fg(Color::Blue)
        };
        let y = body.y + row as u16;
        let line = Line::from(escaped_text(label));
        if line.width() > usize::from(width) {
            frame.render_widget("►", Rect::new(body.right() - 1, y, 1, 1));
        }
        frame.render_widget(
            Paragraph::new(line).style(style),
            Rect::new(body.x + 1, y, width, 1),
        );
    }
}

pub(super) fn render_macho_load_commands(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
) {
    let names = load_command_names(image);
    let longest = names
        .iter()
        .map(String::len)
        .max()
        .unwrap_or(0)
        .max(LOAD_COMMAND_NAME_WIDTH);
    // Two border columns and four margin columns around the names.
    let width = u16::try_from(longest).unwrap_or(u16::MAX).saturating_add(8);
    render_name_list(
        frame,
        area,
        Line::from(" Load Commands ").centered(),
        width,
        names.iter().map(String::as_str),
        selected,
    );
}

fn flag_cell(value: u32, name: &str) -> String {
    format!(" {value:08X}:{:<23}", clipped(name, 23))
}

fn set_flags(flags: u32, names: &[(u32, &str)]) -> Vec<String> {
    let known = names.iter().fold(0, |mask, (bit, _)| mask | bit);
    names
        .iter()
        .filter(|(bit, _)| flags & bit != 0)
        .map(|(bit, name)| flag_cell(*bit, name))
        .chain((flags & !known != 0).then(|| flag_cell(flags & !known, "unknown")))
        .collect()
}

/// HIEW's flag view: two 33-column lists separated by a bar, 69 columns wide.
fn render_flag_columns(frame: &mut Frame<'_>, area: Rect, left: &[String], right: &[String]) {
    let blank = " ".repeat(33);
    let rows: Vec<String> = (0..left.len().max(right.len()))
        .map(|row| {
            format!(
                "{:<33}│{:<33}",
                left.get(row).unwrap_or(&blank),
                right.get(row).unwrap_or(&blank)
            )
        })
        .collect();
    render_table(
        frame,
        area,
        FLAG_VIEW_WIDTH,
        fitted_height(area, rows.len()),
        "",
        "",
        &rows,
        usize::MAX,
    );
}

/// HIEW 8.63 lists the set header flags from the highest bit, the upper half
/// of the word on the left and the lower half on the right.
pub(super) fn render_macho_flags(frame: &mut Frame<'_>, area: Rect, image: &Executable) {
    let flags = macho_flags(image).unwrap_or(0);
    let cells = |bits: std::ops::Range<u32>| -> Vec<String> {
        bits.rev()
            .filter(|bit| flags & (1 << bit) != 0)
            .map(|bit| {
                let name = HEADER_FLAGS.get(bit as usize).copied().unwrap_or("");
                format!(" {:08X}:{:<22} ", 1_u32 << bit, clipped(name, 22))
            })
            .collect()
    };
    render_flag_columns(frame, area, &cells(16..32), &cells(0..16));
}

/// The flags of the selected Mach-O section or segment: the checked row, or
/// a tolerant reading's stored and valid value (HDR-05).
pub(super) fn row_flags(
    image: &Executable,
    table: &str,
    selected: usize,
    checked: impl Fn(usize) -> Option<u32>,
) -> Option<u32> {
    if image.inspection.is_none() {
        return checked(selected);
    }
    cell(image, &format!("{table}[{selected}].Flags"))
        .and_then(|cell| cell.value())
        .and_then(|flags| u32::try_from(flags).ok())
}

pub(super) fn render_section_flags(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
) {
    let Some(flags) = row_flags(image, "Section", selected, |index| {
        image
            .macho_sections()
            .get(index)
            .map(|section| section.flags)
    }) else {
        return;
    };
    let kind = flags & 0xff;
    let left = set_flags(flags & 0xff00_0000, &SECTION_USER_ATTRIBUTES);
    let mut right = set_flags(flags & 0x00ff_ff00, &SECTION_SYSTEM_ATTRIBUTES);
    right.push(flag_cell(
        kind,
        SECTION_TYPES
            .get(kind as usize)
            .copied()
            .unwrap_or("unknown"),
    ));
    render_flag_columns(frame, area, &left, &right);
}

pub(super) fn render_segment_flags(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    selected: usize,
) {
    let Some(flags) = row_flags(image, "Segment", selected, |index| {
        image
            .macho_segments()
            .get(index)
            .map(|segment| segment.flags)
    }) else {
        return;
    };
    let cells = set_flags(flags, &SEGMENT_FLAGS);
    let split = cells.len().div_ceil(2);
    render_flag_columns(frame, area, &cells[..split], &cells[split..]);
}

pub(super) fn has_elf_symbol_table(image: &Executable) -> bool {
    image
        .elf_sections()
        .iter()
        .any(|section| matches!(section.kind, SHT_SYMTAB | SHT_DYNSYM))
}

pub(super) fn has_macho_symbol_table(image: &Executable) -> bool {
    image.records.iter().any(|record| {
        record.kind == StructureKind::LoadCommand && record.name.ends_with(" LC_SYMTAB")
    })
}

fn symbol_binding(binding: u8) -> String {
    match binding {
        0 => "LOC".into(),
        1 => "GLOB".into(),
        2 => "WEAK".into(),
        other => format!("?{other}"),
    }
}

/// HIEW 8.63 shows `STT_TLS` as `?6`; FUNC, SECT and FILE are hiewbie labels.
fn symbol_type(kind: u8) -> String {
    match kind {
        0 => "NONE".into(),
        1 => "OBJ".into(),
        2 => "FUNC".into(),
        3 => "SECT".into(),
        4 => "FILE".into(),
        other => format!("?{other}"),
    }
}

/// HIEW shows `st_shndx` as a signed 16-bit number, so `SHN_ABS` is `-15`.
fn symbol_section(section: u16) -> i16 {
    i16::from_ne_bytes(section.to_ne_bytes())
}

fn elf_symbol_row(row: &ElfSymbolRow, name_width: Option<usize>) -> String {
    let binding = symbol_binding(row.binding);
    let kind = symbol_type(row.kind);
    let index = symbol_section(row.section);
    match name_width {
        Some(width) => format!(
            "{:>4}{:>6} {:<width$} {binding:<4} {kind:<4}{index:>6} ",
            row.table,
            row.index,
            clipped(&row.name, width),
        ),
        None => format!(
            "{:>4}{:>6} {:<24} {:08X} {:08X} {binding:<4} {kind:<4}{index:>6} ",
            row.table,
            row.index,
            clipped(&row.name, 24),
            row.value,
            row.size,
        ),
    }
}

fn macho_symbol_row(row: &MachOSymbolRow, wide: bool, name_width: usize) -> String {
    let value = if wide {
        wide_hex(row.value)
    } else {
        format!("{:08X}", row.value)
    };
    // The name ends one column before the border. HIEW marks a cut with `>`.
    let name_width = name_width.saturating_sub(1);
    let name = escaped_text(&row.name);
    let name = if name.chars().count() > name_width {
        let shown = name_width.saturating_sub(1);
        name.chars().take(shown).chain(Some('>')).collect()
    } else {
        name
    };
    format!(
        " {:>5} {:02X} {:>3} {:04X} {value} {name:<name_width$} ",
        row.index, row.kind, row.section, row.description,
    )
}

/// HIEW SymTbl: every stored ELF symbol table entry or Mach-O `nlist` entry.
pub(super) fn render_symbol_table(
    frame: &mut Frame<'_>,
    area: Rect,
    image: &Executable,
    symbols: Option<&SymbolTable>,
    list: Option<&SymbolTableFilter>,
    selected: usize,
) {
    let shown = list.map_or(&[][..], SymbolTableFilter::rows);
    // The mask stands in the middle of the lower border, as in the PE lists.
    let footer = list
        .and_then(SymbolTableFilter::mask)
        .map(escaped_text)
        .unwrap_or_default();
    let footer = Line::from(footer).centered();
    let flexible = area.width.saturating_sub(SYMBOL_TABLE_MARGIN);
    // The interior is two columns narrower than the frame.
    let interior = usize::from(flexible.saturating_sub(2));
    let elf_rows = symbols.map_or(&[][..], SymbolTable::elf_rows);
    let macho_rows = symbols.map_or(&[][..], SymbolTable::macho_rows);
    if is_elf(image) {
        let height = area.height.saturating_sub(ELF_SYMBOL_TABLE_MARGIN);
        let (width, name_width, title) = if image.format == BinaryFormat::Elf64 {
            // Sec, Num, Bind, Type, Index, and their separators take 28 columns.
            let name_width = interior.saturating_sub(28);
            let title = format!(
                "═ Sec  Num {:<width$}Bind Type Index ",
                "Name",
                width = name_width + 1
            );
            (flexible, Some(name_width), title)
        } else {
            let title =
                "═Sec   Num Name                     Value    Size     Bind Type Index".to_owned();
            (ELF_TABLE_WIDTH, None, title)
        };
        let rows: Vec<String> = shown
            .iter()
            .filter_map(|&row| elf_rows.get(row))
            .map(|row| elf_symbol_row(row, name_width))
            .collect();
        render_table(frame, area, width, height, &title, footer, &rows, selected);
        return;
    }
    let wide = image.format == BinaryFormat::MachO64;
    // Number, type, section, descriptor, value, and separators.
    let fixed = if wide { 37 } else { 28 };
    let name_width = interior.saturating_sub(fixed);
    let title = "═ #### Tp Sec Desc    Value ";
    let rows: Vec<String> = shown
        .iter()
        .filter_map(|&row| macho_rows.get(row))
        .map(|row| macho_symbol_row(row, wide, name_width))
        .collect();
    render_table(
        frame,
        area,
        flexible,
        fitted_height(area, rows.len()),
        title,
        footer,
        &rows,
        selected,
    );
}
